//! Disposable, authenticated display copies of complete message pages.
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, Generate, KeyInit, Payload},
};
use chapchoo_protocol::conversations::{MessagePageFrame, MessageRegion, message_page_frame::Part};
use diesel::{
    Connection, OptionalExtension, RunQueryDsl, SqliteConnection, sql_query,
    sql_types::{BigInt, Binary, Text},
};
use prost::Message;
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use security_framework_sys::base::errSecItemNotFound;
use std::fmt::Write as _;
use zeroize::Zeroizing;

use super::registry::AccountKey;

const KEYCHAIN: &str = "me.hardtack.chapchoo.desktop.read-cache.v1";
const OUTBOX_KEYCHAIN: &str = "me.hardtack.chapchoo.desktop.chat-outbox.v1";
static OUTBOX_KEY_LOCK: Mutex<()> = Mutex::new(());

/// Recover the app's AES-GCM key for the bundled WKWebView's private outbox.
#[tauri::command]
pub(crate) async fn desktop_chat_outbox_key() -> Result<Vec<u8>, &'static str> {
    tokio::task::spawn_blocking(|| {
        let _guard = OUTBOX_KEY_LOCK
            .lock()
            .map_err(|_| "chat_storage_unavailable")?;
        match get_generic_password(OUTBOX_KEYCHAIN, "outbox") {
            Ok(bytes) if bytes.len() == 32 => Ok(bytes),
            Err(error) if error.code() == errSecItemNotFound => {
                let key = Zeroizing::new(<[u8; 32]>::from(
                    chacha20poly1305::Key::try_generate()
                        .map_err(|_| "chat_storage_unavailable")?,
                ));
                set_generic_password(OUTBOX_KEYCHAIN, "outbox", key.as_slice())
                    .map_err(|_| "chat_storage_unavailable")?;
                Ok(key.to_vec())
            }
            _ => Err("chat_storage_unavailable"),
        }
    })
    .await
    .map_err(|_| "chat_storage_unavailable")?
}

const TTL: i64 = 7 * 24 * 60 * 60;
const PAGE_LIMIT: usize = 2 * 1024 * 1024;
const TOTAL_LIMIT: i64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(super) struct Cache {
    path: PathBuf,
    epoch: Arc<AtomicU64>,
    mutation: Arc<Mutex<()>>,
}

#[derive(Clone, Debug)]
pub(super) struct CacheScope {
    account: String,
    installation: String,
    item: String,
}

impl CacheScope {
    pub(super) fn new(account: &AccountKey, origin: &str, team: &str, agent: &str) -> Self {
        let installation = fingerprint([account.installation_address.as_str()]);
        let account = fingerprint([&installation, account.account_id.as_str()]);
        let item = fingerprint([&account, origin, team, agent]);
        Self {
            account,
            installation,
            item,
        }
    }
}

#[derive(Clone, prost::Message)]
pub(super) struct CachedPage {
    #[prost(message, repeated, tag = "1")]
    pub(super) frames: Vec<MessagePageFrame>,
}

impl CachedPage {
    pub(super) fn region(&self) -> Option<&MessageRegion> {
        match self.frames.first()?.part.as_ref()? {
            Part::Region(region) => Some(region),
            Part::Body(_) => None,
        }
    }

    fn messages(
        &self,
    ) -> Option<
        Vec<(
            chapchoo_protocol::conversations::MessageMetadata,
            Vec<MessagePageFrame>,
        )>,
    > {
        let mut frames = self.frames.iter().skip(1);
        let mut messages = Vec::new();
        for metadata in &self.region()?.messages {
            let mut size = 0_i64;
            let mut body = Vec::new();
            while size < metadata.total_bytes {
                let frame = frames.next()?;
                let Some(Part::Body(chunk)) = &frame.part else {
                    return None;
                };
                if i64::from(chunk.offset) != size
                    || chunk.total_bytes != metadata.total_bytes
                    || chunk.content.is_empty()
                {
                    return None;
                }
                size = size.checked_add(i64::try_from(chunk.content.len()).ok()?)?;
                body.push(frame.clone());
            }
            if size != metadata.total_bytes {
                return None;
            }
            messages.push((metadata.clone(), body));
        }
        frames.next().is_none().then_some(messages)
    }

    fn updated(self, older: Option<Self>, after: Option<i64>) -> Option<Self> {
        let region = self.region()?;
        let conversation_id = region.conversation_id.clone()?;
        let mut newer = self.messages()?;
        if newer.is_empty() {
            return None;
        }
        if let Some(after) = after.filter(|_| !region.reset) {
            let existing = older?;
            let previous = existing.region()?;
            if previous.conversation_id.as_deref() != Some(&conversation_id)
                || previous.messages.last()?.receipt_order != after
                || newer.first()?.0.receipt_order != after.checked_add(1)?
            {
                return None;
            }
            let mut messages = existing.messages()?;
            messages.append(&mut newer);
            newer = messages;
        }
        if newer
            .windows(2)
            .any(|pair| pair[0].0.receipt_order.checked_add(1) != Some(pair[1].0.receipt_order))
        {
            return None;
        }
        let keep = newer.len().saturating_sub(25);
        let through = newer.last()?.0.receipt_order;
        if through > region.through {
            return None;
        }
        let mut frames = vec![MessagePageFrame {
            part: Some(Part::Region(MessageRegion {
                conversation_id: Some(conversation_id),
                through,
                messages: newer
                    .iter()
                    .skip(keep)
                    .map(|(metadata, _)| metadata.clone())
                    .collect(),
                reset: true,
                cache_verified: false,
            })),
        }];
        frames.extend(newer.into_iter().skip(keep).flat_map(|(_, frames)| frames));
        Some(Self { frames })
    }
}

#[derive(diesel::QueryableByName)]
struct Snapshot {
    #[diesel(sql_type = Binary)]
    value: Vec<u8>,
    #[diesel(sql_type = BigInt)]
    saved: i64,
}

#[derive(diesel::QueryableByName)]
struct Owner {
    #[diesel(sql_type = Text)]
    owner: String,
}

impl Cache {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            epoch: Arc::new(AtomicU64::new(0)),
            mutation: Arc::new(Mutex::new(())),
        }
    }

    pub(super) fn ticket(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub(super) fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    fn database(&self) -> Option<SqliteConnection> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.path)
            .ok()?;
        let path = self.path.join("messages-v1.sqlite");
        let mut connection = SqliteConnection::establish(path.to_str()?).ok()?;
        sql_query(
            "CREATE TABLE IF NOT EXISTS snapshots (
                item TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, installation TEXT NOT NULL,
                value BLOB NOT NULL, saved INTEGER NOT NULL
            )",
        )
        .execute(&mut connection)
        .ok()?;
        Some(connection)
    }

    pub(super) fn lookup(&self, ticket: u64, scope: &CacheScope) -> Option<CachedPage> {
        let _held = self.mutation.lock().ok()?;
        if self.ticket() != ticket || !self.path.join("messages-v1.sqlite").is_file() {
            return None;
        }
        read_page(&mut self.database()?, scope, seconds()?)
    }

    pub(super) fn save(
        &self,
        ticket: u64,
        scope: &CacheScope,
        page: CachedPage,
        after: Option<i64>,
    ) {
        let Ok(_held) = self.mutation.lock() else {
            return;
        };
        if self.ticket() != ticket {
            return;
        }
        let _ = (|| {
            let now = seconds()?;
            let mut db = self.database()?;
            let previous = after.and_then(|_| read_page(&mut db, scope, now));
            let page = page.updated(previous, after)?;
            if page.encoded_len() > PAGE_LIMIT {
                return None;
            }
            let cipher = cipher(&scope.account, true)?;
            let nonce = XNonce::try_generate().ok()?;
            let encrypted = cipher
                .encrypt(
                    &nonce,
                    Payload {
                        msg: &page.encode_to_vec(),
                        aad: &associated(scope, now),
                    },
                )
                .ok()?;
            let mut value = nonce.to_vec();
            value.extend(encrypted);
            db.transaction::<_, diesel::result::Error, _>(|db| {
                sql_query("INSERT OR REPLACE INTO snapshots(item,owner,installation,value,saved) VALUES(?,?,?,?,?)")
                    .bind::<Text, _>(&scope.item)
                    .bind::<Text, _>(&scope.account)
                    .bind::<Text, _>(&scope.installation)
                    .bind::<Binary, _>(value)
                    .bind::<BigInt, _>(now)
                    .execute(db)?;
                sql_query("DELETE FROM snapshots WHERE saved < ? OR item IN (
                    SELECT item FROM snapshots WHERE owner=? ORDER BY saved DESC, item DESC LIMIT -1 OFFSET 20
                )")
                    .bind::<BigInt, _>(now - TTL)
                    .bind::<Text, _>(&scope.account)
                    .execute(db)?;
                sql_query("DELETE FROM snapshots WHERE item IN (
                    SELECT item FROM (
                        SELECT item, SUM(length(value)) OVER (ORDER BY saved DESC, item DESC) AS total
                        FROM snapshots
                    ) WHERE total > ?
                )")
                    .bind::<BigInt, _>(TOTAL_LIMIT)
                    .execute(db)?;
                Ok(())
            }).ok()?;
            Some(())
        })();
    }

    pub(super) fn purge_item(&self, scope: &CacheScope) {
        let Ok(_held) = self.mutation.lock() else {
            return;
        };
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if !self.path.join("messages-v1.sqlite").is_file() {
            return;
        }
        if let Some(mut db) = self.database() {
            let _ = sql_query("DELETE FROM snapshots WHERE item=?")
                .bind::<Text, _>(&scope.item)
                .execute(&mut db);
        }
    }

    pub(super) fn purge(&self, installation_address: &str, account_id: Option<&str>) {
        let Ok(_held) = self.mutation.lock() else {
            return;
        };
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let installation = fingerprint([installation_address]);
        if let Some(id) = account_id {
            let owner = fingerprint([installation.as_str(), id]);
            let _ = delete_generic_password(KEYCHAIN, &owner);
            if !self.path.join("messages-v1.sqlite").is_file() {
                return;
            }
            if let Some(mut db) = self.database() {
                let _ = sql_query("DELETE FROM snapshots WHERE owner=?")
                    .bind::<Text, _>(owner)
                    .execute(&mut db);
            }
        } else if self.path.join("messages-v1.sqlite").is_file()
            && let Some(mut db) = self.database()
        {
            let owners = sql_query("SELECT DISTINCT owner FROM snapshots WHERE installation=?")
                .bind::<Text, _>(&installation)
                .load::<Owner>(&mut db)
                .unwrap_or_default();
            for owner in owners {
                let _ = delete_generic_password(KEYCHAIN, &owner.owner);
            }
            let _ = sql_query("DELETE FROM snapshots WHERE installation=?")
                .bind::<Text, _>(installation)
                .execute(&mut db);
        }
    }
}

fn read_page(db: &mut SqliteConnection, scope: &CacheScope, now: i64) -> Option<CachedPage> {
    let row =
        sql_query("SELECT value,saved FROM snapshots WHERE item=? AND saved >= ? AND saved <= ?")
            .bind::<Text, _>(&scope.item)
            .bind::<BigInt, _>(now - TTL)
            .bind::<BigInt, _>(now)
            .get_result::<Snapshot>(db)
            .optional()
            .ok()??;
    let (nonce, content) = row.value.split_at_checked(24)?;
    let nonce = XNonce::try_from(nonce).ok()?;
    let cipher = cipher(&scope.account, false)?;
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: content,
                    aad: &associated(scope, row.saved),
                },
            )
            .ok()?,
    );
    CachedPage::decode(plaintext.as_slice()).ok()
}

fn cipher(account: &str, create: bool) -> Option<XChaCha20Poly1305> {
    match get_generic_password(KEYCHAIN, account) {
        Ok(bytes) => XChaCha20Poly1305::new_from_slice(&Zeroizing::new(bytes)).ok(),
        Err(error) if create && error.code() == errSecItemNotFound => {
            let key = Zeroizing::new(<[u8; 32]>::from(
                chacha20poly1305::Key::try_generate().ok()?,
            ));
            set_generic_password(KEYCHAIN, account, key.as_slice()).ok()?;
            XChaCha20Poly1305::new_from_slice(key.as_slice()).ok()
        }
        Err(_) => None,
    }
}

fn fingerprint<const N: usize>(parts: [&str; N]) -> String {
    let digest = chapchoo_crypto::payload_fingerprint(KEYCHAIN, &parts.map(str::as_bytes));
    let mut label = String::with_capacity(64);
    for byte in digest {
        let _ = write!(label, "{byte:02x}");
    }
    label
}

fn seconds() -> Option<i64> {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()
}

fn associated(scope: &CacheScope, saved: i64) -> Vec<u8> {
    [
        KEYCHAIN.as_bytes(),
        scope.item.as_bytes(),
        &saved.to_be_bytes(),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_protocol::conversations::{FieldChunk, MessageMetadata};

    fn page(orders: &[i64], through: i64) -> CachedPage {
        let mut frames = vec![MessagePageFrame {
            part: Some(Part::Region(MessageRegion {
                conversation_id: Some("conversation".into()),
                through,
                messages: orders
                    .iter()
                    .map(|order| MessageMetadata {
                        id: format!("receipt-{order}"),
                        receipt_order: *order,
                        total_bytes: 1,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })),
        }];
        frames.extend(orders.iter().map(|_| MessagePageFrame {
            part: Some(Part::Body(FieldChunk {
                offset: 0,
                total_bytes: 1,
                content: vec![b'x'],
            })),
        }));
        CachedPage { frames }
    }

    #[test]
    fn cache_keeps_only_a_contiguous_recent_tail() -> Result<(), &'static str> {
        let initial = page(&(1..=25).collect::<Vec<_>>(), 25);
        let next = page(&[26, 27], 30)
            .updated(Some(initial.clone()), Some(25))
            .ok_or("Contiguous cache update was lost")?;
        let region = next.region().ok_or("Missing message region")?;
        assert_eq!(region.messages.len(), 25);
        assert_eq!(region.messages[0].receipt_order, 3);
        assert_eq!(region.through, 27);
        assert!(page(&[27], 27).updated(Some(initial), Some(25)).is_none());
        Ok(())
    }

    #[test]
    fn cache_rejects_incomplete_bodies() {
        let mut incomplete = page(&[1, 2], 2);
        incomplete.frames.pop();
        assert!(incomplete.updated(None, None).is_none());
    }
}
