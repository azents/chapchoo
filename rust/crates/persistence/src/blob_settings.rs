//! Typed Admin settings for the Hosted Blob consumer. No remote I/O occurs here.

use crate::{Store, StoreError, models::authenticate, store::operation};
use chapchoo_crypto::{
    CredentialCipher, ExternalSecret, ExternalSecretContext, ExternalSecretEnvelope,
    ExternalSecretKind, ExternalSecretOwner, SecretDigest,
};
use chapchoo_domain::{EffectiveSetting, SettingSource};
use diesel::{
    OptionalExtension, QueryableByName,
    sql_types::{BigInt, Binary, Bool, Integer, Nullable, Text},
};
use diesel_async::RunQueryDsl;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fmt,
    sync::Arc,
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobField {
    Endpoint,
    Region,
    Bucket,
    Prefix,
    AccessKeyId,
    SecretAccessKey,
    SessionToken,
    Admission,
}

impl BlobField {
    pub const ALL: [Self; 8] = [
        Self::Endpoint,
        Self::Region,
        Self::Bucket,
        Self::Prefix,
        Self::AccessKeyId,
        Self::SecretAccessKey,
        Self::SessionToken,
        Self::Admission,
    ];

    pub const fn environment(self) -> &'static str {
        match self {
            Self::Endpoint => "CHAPCHOO_ATTACHMENT_S3_ENDPOINT",
            Self::Region => "CHAPCHOO_ATTACHMENT_S3_REGION",
            Self::Bucket => "CHAPCHOO_ATTACHMENT_S3_BUCKET",
            Self::Prefix => "CHAPCHOO_ATTACHMENT_S3_PREFIX",
            Self::AccessKeyId => "CHAPCHOO_ATTACHMENT_S3_ACCESS_KEY_ID",
            Self::SecretAccessKey => "CHAPCHOO_ATTACHMENT_S3_SECRET_ACCESS_KEY",
            Self::SessionToken => "CHAPCHOO_ATTACHMENT_S3_SESSION_TOKEN",
            Self::Admission => "CHAPCHOO_ATTACHMENT_ADMISSION",
        }
    }

    pub const fn is_secret(self) -> bool {
        matches!(
            self,
            Self::AccessKeyId | Self::SecretAccessKey | Self::SessionToken
        )
    }
}

/// A process's deployment bindings stay outside serialization and database writes.
pub struct BlobOverrides(BTreeMap<BlobField, OsString>);

impl BlobOverrides {
    pub fn capture(read: impl Fn(&'static str) -> Option<OsString>) -> Self {
        Self(
            BlobField::ALL
                .into_iter()
                .filter_map(|field| read(field.environment()).map(|value| (field, value)))
                .collect(),
        )
    }

    fn has_deployment_connection(&self) -> bool {
        BlobField::ALL
            .into_iter()
            .filter(|field| !matches!(field, BlobField::Admission | BlobField::SessionToken))
            .all(|field| self.0.contains_key(&field))
    }

    /// A saved address is not permission to make outbound storage requests.
    /// The existing endpoint binding selects and authorizes exactly one
    /// canonical HTTPS address for this process.
    pub fn deployment_endpoint(&self) -> Result<Option<url::Url>, StoreError> {
        self.0
            .get(&BlobField::Endpoint)
            .map(|raw| {
                let value = raw.to_str().ok_or(StoreError::InvalidInput)?;
                if !valid_value(BlobField::Endpoint, value) {
                    return Err(StoreError::InvalidInput);
                }
                url::Url::parse(value).map_err(|_| StoreError::InvalidInput)
            })
            .transpose()
    }
}

impl fmt::Debug for BlobOverrides {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.keys()).finish()
    }
}

/// Deployment-owned view for Admin. Declaring one private field does not
/// copy its value or make it available for a consumer's live selection.
#[derive(Debug, Clone)]
pub struct BlobAdminPolicy {
    overrides: Arc<BlobOverrides>,
    private: Option<BTreeSet<BlobField>>,
    optional_token: bool,
}

impl BlobAdminPolicy {
    pub fn local(overrides: Arc<BlobOverrides>) -> Self {
        Self {
            overrides,
            private: Some(BTreeSet::new()),
            optional_token: false,
        }
    }

    pub fn split(overrides: Arc<BlobOverrides>, declaration: Option<&str>) -> Self {
        let parse = || {
            let mut fields = BTreeSet::new();
            let mut optional_token = false;
            let declaration = declaration?;
            if overrides.0.keys().any(|field| field.is_secret()) {
                return None;
            }
            if !declaration.is_empty() {
                for name in declaration.split(',') {
                    let (name, optional) = name
                        .strip_suffix('?')
                        .map_or((name, false), |name| (name, true));
                    let field = BlobField::ALL
                        .into_iter()
                        .find(|field| field.is_secret() && field.environment() == name)?;
                    if !fields.insert(field) || (optional && field != BlobField::SessionToken) {
                        return None;
                    }
                    optional_token |= optional;
                }
            }
            Some((fields, optional_token))
        };
        let (private, optional_token) = parse()
            .map_or((None, false), |(fields, optional_token)| {
                (Some(fields), optional_token)
            });
        Self {
            overrides,
            private,
            optional_token,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BlobAdminScope<'a> {
    overrides: &'a BlobOverrides,
    // `Some` with an empty set means the declarations are available and
    // no secret is externally held from this settings boundary.
    private: Option<&'a BTreeSet<BlobField>>,
    known: bool,
    optional_token: bool,
}

impl<'a> From<&'a BlobOverrides> for BlobAdminScope<'a> {
    fn from(overrides: &'a BlobOverrides) -> Self {
        Self {
            overrides,
            private: None,
            known: true,
            optional_token: false,
        }
    }
}

impl<'a> From<&'a BlobAdminPolicy> for BlobAdminScope<'a> {
    fn from(policy: &'a BlobAdminPolicy) -> Self {
        Self {
            overrides: &policy.overrides,
            private: policy.private.as_ref(),
            known: policy.private.is_some(),
            optional_token: policy.optional_token,
        }
    }
}

impl BlobAdminScope<'_> {
    fn known(self, field: BlobField) -> bool {
        self.known && !(self.optional_token && field == BlobField::SessionToken)
    }

    fn external_secret(self, field: BlobField) -> bool {
        self.private.is_some_and(|fields| fields.contains(&field))
    }

    fn writable(self, base: &BlobBase, field: BlobField) -> bool {
        self.known(field)
            && !self.external_secret(field)
            && base.select(self.overrides, field).admin_writable()
    }
}

pub enum BlobEdit {
    Set(String),
    Clear,
}

impl fmt::Debug for BlobEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Set(_) => "Set([REDACTED])",
            Self::Clear => "Clear",
        })
    }
}

impl Drop for BlobEdit {
    fn drop(&mut self) {
        if let Self::Set(value) = self {
            value.zeroize();
        }
    }
}

#[derive(Debug)]
pub struct BlobFieldView {
    pub field: BlobField,
    pub source: Option<SettingSource>,
    pub writable: bool,
    pub configured: bool,
    pub saved_at: Option<i64>,
    pub value: Option<String>,
}

#[derive(Debug)]
pub struct BlobSettingsView {
    pub revision: i64,
    pub fields: Vec<BlobFieldView>,
    pub invalid: Option<BlobField>,
    pub connection_configured: bool,
    pub location_bound: bool,
}

/// Complete private inputs for the worker's bounded SDK operation.
pub struct ChatBlobConnection {
    pub endpoint: url::Url,
    pub bucket: String,
    pub prefix: String,
    pub region: String,
    pub admission: bool,
    pub access_key_id: Zeroizing<String>,
    pub secret_access_key: Zeroizing<String>,
    pub session_token: Option<Zeroizing<String>>,
}

impl fmt::Debug for ChatBlobConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChatBlobConnection([REDACTED])")
    }
}

impl ChatBlobConnection {
    fn same_selection(&self, other: &Self) -> bool {
        self.endpoint == other.endpoint
            && self.bucket == other.bucket
            && self.prefix == other.prefix
            && self.region == other.region
            && self.admission == other.admission
            && self.access_key_id.as_str() == other.access_key_id.as_str()
            && self.secret_access_key.as_str() == other.secret_access_key.as_str()
            && self.session_token.as_ref().map(|value| value.as_str())
                == other.session_token.as_ref().map(|value| value.as_str())
    }

    fn location(&self, cipher: &CredentialCipher) -> Result<SecretDigest, StoreError> {
        location_digest(cipher, &self.endpoint, &self.bucket, &self.prefix)
    }
}

fn location_digest(
    cipher: &CredentialCipher,
    endpoint: &url::Url,
    bucket: &str,
    prefix: &str,
) -> Result<SecretDigest, StoreError> {
    Ok(cipher.external_request_fingerprint(
        &secret_context()?,
        "chat-attachment-location-v1",
        &[
            endpoint.as_str().as_bytes(),
            bucket.as_bytes(),
            prefix.as_bytes(),
        ],
    )?)
}

#[derive(Serialize, Deserialize)]
struct StoredValue(String);

impl Drop for StoredValue {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Default)]
struct BlobBase {
    revision: i64,
    values: BTreeMap<BlobField, StoredValue>,
    changed: BTreeMap<BlobField, i64>,
}

#[derive(diesel::QueryableByName)]
pub(crate) struct Row {
    #[diesel(sql_type = Integer)]
    schema_version: i32,
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    public_payload: String,
    #[diesel(sql_type = Text)]
    field_metadata: String,
    #[diesel(sql_type = Nullable<Binary>)]
    ciphertext: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Binary>)]
    nonce: Option<Vec<u8>>,
}

#[derive(diesel::QueryableByName)]
pub(crate) struct LocationBinding {
    #[diesel(sql_type = Nullable<Binary>)]
    pub(crate) location_digest: Option<Vec<u8>>,
}

macro_rules! lock_location {
    ($connection:expr, $dialect:expr) => {{
        let sql = match $dialect {
            $crate::store::Dialect::Postgres =>
                "SELECT location_digest FROM chat_attachment_blob_binding WHERE singleton=1 FOR UPDATE",
            $crate::store::Dialect::Sqlite =>
                "SELECT location_digest FROM chat_attachment_blob_binding WHERE singleton=1",
        };
        diesel::sql_query(sql)
            .get_result::<$crate::blob_settings::LocationBinding>($connection)
            .await?
            .location_digest
    }};
}

/// Snapshot to revalidate within a grant transaction. This does not by
/// itself authorize a storage request or a target Computer.
pub struct BlobAdmission<'a> {
    pub overrides: &'a BlobOverrides,
    pub selection: &'a ChatBlobConnection,
}

impl fmt::Debug for BlobAdmission<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BlobAdmission([REDACTED])")
    }
}

macro_rules! require_blob_admission {
    ($connection:expr, $dialect:expr, $cipher:expr, $overrides:expr, $expected:expr) => {{
        let binding = $crate::blob_settings::lock_location!($connection, $dialect)
            .ok_or($crate::StoreError::InvalidTransition)?;
        let row = diesel::sql_query($crate::blob_settings::SELECT)
            .get_result::<$crate::blob_settings::Row>($connection)
            .await
            .optional()?;
        $crate::blob_settings::check_admission($cipher, row, &binding, $overrides, $expected)?;
    }};
}
pub(crate) use {lock_location, require_blob_admission};

pub(crate) fn check_admission(
    cipher: &CredentialCipher,
    row: Option<Row>,
    binding: &[u8],
    overrides: &BlobOverrides,
    expected: Option<&ChatBlobConnection>,
) -> Result<(), StoreError> {
    let selected = base(row, cipher)?
        .connection(overrides)
        .map_err(|_| StoreError::InvalidTransition)?
        .ok_or(StoreError::InvalidTransition)?;
    if !selected.admission
        || overrides.deployment_endpoint()?.as_ref() != Some(&selected.endpoint)
        || binding != selected.location(cipher)?.as_bytes()
        || expected.is_some_and(|expected| !selected.same_selection(expected))
    {
        return Err(StoreError::InvalidTransition);
    }
    Ok(())
}

fn secret_context() -> Result<ExternalSecretContext<'static>, StoreError> {
    Ok(ExternalSecretContext::new(
        ExternalSecretOwner::Installation,
        "blob-storage-v1",
        ExternalSecretKind::InstallationSettings,
    )?)
}

pub(crate) const SELECT: &str =
    "SELECT schema_version, revision, public_payload, field_metadata, ciphertext, nonce
                      FROM installation_settings WHERE section='BLOB_STORAGE'";

fn base(row: Option<Row>, cipher: &CredentialCipher) -> Result<BlobBase, StoreError> {
    let Some(row) = row else {
        return Ok(BlobBase::default());
    };
    if row.schema_version != 1 || row.revision <= 0 {
        return Err(StoreError::Integrity);
    }
    let mut values: BTreeMap<BlobField, StoredValue> =
        serde_json::from_str(&row.public_payload).map_err(|_| StoreError::Integrity)?;
    let changed: BTreeMap<BlobField, i64> =
        serde_json::from_str(&row.field_metadata).map_err(|_| StoreError::Integrity)?;
    if values.keys().any(|field| field.is_secret()) {
        return Err(StoreError::Integrity);
    }
    match (row.nonce, row.ciphertext) {
        (Some(nonce), Some(ciphertext)) => {
            let envelope = ExternalSecretEnvelope::from_parts(
                nonce.try_into().map_err(|_| StoreError::Integrity)?,
                ciphertext,
            )?;
            let secret = cipher.recover_external(&secret_context()?, &envelope)?;
            let decoded: BTreeMap<BlobField, StoredValue> =
                serde_json::from_slice(secret.expose()).map_err(|_| StoreError::Integrity)?;
            if decoded.keys().any(|field| !field.is_secret()) {
                return Err(StoreError::Integrity);
            }
            values.extend(decoded);
        }
        (None, None) => {}
        _ => return Err(StoreError::Integrity),
    }
    if !values.keys().eq(changed.keys()) {
        return Err(StoreError::Integrity);
    }
    Ok(BlobBase {
        revision: row.revision,
        values,
        changed,
    })
}

impl BlobBase {
    fn select<'a>(
        &'a self,
        overrides: &'a BlobOverrides,
        field: BlobField,
    ) -> EffectiveSetting<Option<&'a str>> {
        EffectiveSetting::resolve(
            field.environment(),
            overrides.0.get(&field).map(|value| value.to_str()),
            self.values
                .get(&field)
                .zip(self.changed.get(&field))
                .map(|(value, changed)| (Some(value.0.as_str()), *changed)),
        )
    }

    fn view(&self, policy: BlobAdminScope<'_>, location_bound: bool) -> BlobSettingsView {
        let validation = self.validate_fields(policy);
        let fields = BlobField::ALL
            .into_iter()
            .map(|field| {
                let effective = self.select(policy.overrides, field);
                let source = policy.known(field).then(|| {
                    if policy.external_secret(field) {
                        SettingSource::Environment(field.environment())
                    } else {
                        effective.source()
                    }
                });
                let writable = policy.writable(self, field);
                let saved_at = effective.saved_at();
                let configured = source.is_some_and(|source| source != SettingSource::Unset);
                let value = if field.is_secret() || !policy.known(field) {
                    None
                } else {
                    effective
                        .into_value()
                        .flatten()
                        .filter(|value| valid_value(field, value))
                        .map(str::to_owned)
                };
                BlobFieldView {
                    field,
                    source,
                    writable,
                    configured,
                    saved_at,
                    value,
                }
            })
            .collect();
        BlobSettingsView {
            revision: self.revision,
            fields,
            invalid: if policy.known { validation.err() } else { None },
            connection_configured: policy.known
                && policy.private.is_none_or(BTreeSet::is_empty)
                && validation == Ok(true),
            location_bound,
        }
    }

    fn validate(&self, overrides: &BlobOverrides) -> Result<bool, BlobField> {
        self.validate_fields(overrides.into())
    }

    fn validate_fields(&self, policy: BlobAdminScope<'_>) -> Result<bool, BlobField> {
        use BlobField as F;
        let mut any_connection = false;
        let mut missing = None;
        let mut admitted = false;
        for field in F::ALL {
            if field == F::SessionToken && policy.optional_token {
                continue;
            }
            if policy.external_secret(field) {
                any_connection = true;
                continue;
            }
            let selected = self.select(policy.overrides, field).into_value();
            let Some(value) = selected else {
                if !matches!(field, F::Admission | F::SessionToken) {
                    missing.get_or_insert(field);
                }
                continue;
            };
            let value = value.ok_or(field)?;
            if !valid_value(field, value) {
                return Err(field);
            }
            if field == F::Admission {
                admitted = value == "true";
            } else {
                any_connection = true;
            }
        }
        if (any_connection || admitted)
            && let Some(field) = missing
        {
            return Err(field);
        }
        Ok(any_connection)
    }

    fn connection(
        &self,
        overrides: &BlobOverrides,
    ) -> Result<Option<ChatBlobConnection>, BlobField> {
        use BlobField as F;
        if !self.validate(overrides)? {
            return Ok(None);
        }
        let selected = |field| self.select(overrides, field).into_value().flatten();
        let required = |field| selected(field).ok_or(field);
        Ok(Some(ChatBlobConnection {
            endpoint: url::Url::parse(required(F::Endpoint)?).map_err(|_| F::Endpoint)?,
            region: required(F::Region)?.to_owned(),
            bucket: required(F::Bucket)?.to_owned(),
            prefix: required(F::Prefix)?.to_owned(),
            admission: selected(F::Admission) == Some("true"),
            access_key_id: Zeroizing::new(required(F::AccessKeyId)?.to_owned()),
            secret_access_key: Zeroizing::new(required(F::SecretAccessKey)?.to_owned()),
            session_token: selected(F::SessionToken).map(|value| Zeroizing::new(value.to_owned())),
        }))
    }

    /// The recorded location constrains routing, not which credential or
    /// region the consumer may use to reach it. The caller validates the
    /// effective settings before comparing the location.
    fn location(
        &self,
        overrides: &BlobOverrides,
        cipher: &CredentialCipher,
    ) -> Result<Option<SecretDigest>, StoreError> {
        let selected = |field| self.select(overrides, field).into_value().flatten();
        let (Some(endpoint), Some(bucket), Some(prefix)) = (
            selected(BlobField::Endpoint),
            selected(BlobField::Bucket),
            selected(BlobField::Prefix),
        ) else {
            return Ok(None);
        };
        let endpoint = url::Url::parse(endpoint).map_err(|_| StoreError::InvalidInput)?;
        location_digest(cipher, &endpoint, bucket, prefix).map(Some)
    }
}

fn valid_value(field: BlobField, value: &str) -> bool {
    use BlobField as F;
    if value.is_empty() || value.len() > 8192 || value.chars().any(char::is_control) {
        return false;
    }
    match field {
        F::Endpoint => url::Url::parse(value).is_ok_and(|endpoint| {
            endpoint.scheme() == "https"
                && endpoint.host().is_some()
                && endpoint.username().is_empty()
                && endpoint.password().is_none()
                && endpoint.query().is_none()
                && endpoint.fragment().is_none()
                && endpoint.path() == "/"
        }),
        F::Bucket => {
            (3..=63).contains(&value.len())
                && value.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.')
                })
                && value.as_bytes()[0].is_ascii_alphanumeric()
                && value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
        }
        F::Prefix => {
            value.len() <= 512
                && value.split('/').all(|part| {
                    !part.is_empty()
                        && !matches!(part, "." | "..")
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                })
        }
        F::Admission => matches!(value, "true" | "false"),
        F::Region => {
            value.len() <= 128
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        F::AccessKeyId | F::SecretAccessKey | F::SessionToken => {
            value.len() <= 8192 && !value.chars().any(char::is_whitespace)
        }
    }
}

#[derive(Clone, Copy)]
enum BlobConnectionUse<'a> {
    Inspect,
    Bound,
    InitialDeployment,
    Bind(&'a ChatBlobConnection),
}

impl Store {
    /// Observe the bound policy for an advisory UI projection. One read
    /// observes the binding and settings together without taking write locks.
    pub async fn bound_chat_blob_admission_available(
        &self,
        overrides: &BlobOverrides,
    ) -> Result<bool, StoreError> {
        #[derive(diesel::QueryableByName)]
        struct Observation {
            #[diesel(sql_type = Binary)]
            location_digest: Vec<u8>,
            #[diesel(embed)]
            setting: Row,
        }
        const QUERY: &str =
            "SELECT b.location_digest, COALESCE(s.schema_version,1) AS schema_version,
                COALESCE(s.revision,0) AS revision, COALESCE(s.public_payload,'{}') AS public_payload,
                COALESCE(s.field_metadata,'{}') AS field_metadata,s.ciphertext,s.nonce
             FROM chat_attachment_blob_binding b
             LEFT JOIN installation_settings s ON s.section='BLOB_STORAGE'
             WHERE b.singleton=1 AND b.location_digest IS NOT NULL";
        let observed = match &self.pools {
            crate::store::Pools::Postgres(pool) => {
                let mut connection = pool.get().await.map_err(StoreError::pool)?;
                diesel::sql_query(QUERY)
                    .get_result::<Observation>(&mut *connection)
                    .await
                    .optional()?
            }
            crate::store::Pools::Sqlite(pool) => {
                let mut connection = pool.get().await.map_err(StoreError::pool)?;
                diesel::sql_query(QUERY)
                    .get_result::<Observation>(&mut *connection)
                    .await
                    .optional()?
            }
        };
        let Some(observed) = observed else {
            return Ok(false);
        };
        let row = (observed.setting.revision != 0).then_some(observed.setting);
        match check_admission(
            &self.cipher,
            row,
            &observed.location_digest,
            overrides,
            None,
        ) {
            Ok(()) => Ok(true),
            Err(StoreError::InvalidInput | StoreError::InvalidTransition) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Inspect candidate settings without pinning a previously unused location.
    /// The result is not authorization to make requests to a remote endpoint.
    pub async fn inspect_chat_blob_connection(
        &self,
        overrides: &BlobOverrides,
    ) -> Result<Option<ChatBlobConnection>, StoreError> {
        self.chat_blob_connection(overrides, BlobConnectionUse::Inspect)
            .await
    }

    /// Resolve the current credentials for the existing bound location only.
    /// This never binds a candidate and does not grant network authority.
    pub async fn resolve_bound_chat_blob_connection(
        &self,
        overrides: &BlobOverrides,
    ) -> Result<Option<ChatBlobConnection>, StoreError> {
        self.chat_blob_connection(overrides, BlobConnectionUse::Bound)
            .await
    }

    /// Obtain a candidate for the automatic deployment-owned first check.
    /// It is not bound and an already bound location needs no initial check.
    pub async fn initial_deployment_chat_blob_connection(
        &self,
        overrides: &BlobOverrides,
    ) -> Result<Option<ChatBlobConnection>, StoreError> {
        if !overrides.has_deployment_connection() {
            return Ok(None);
        }
        self.chat_blob_connection(overrides, BlobConnectionUse::InitialDeployment)
            .await
    }

    /// Commit the exact selection after the caller has checked the destination
    /// trust policy and verified the connection. The caller must be the
    /// controlled worker activation path, not an Admin RPC handler.
    pub async fn bind_checked_chat_blob_connection(
        &self,
        overrides: &BlobOverrides,
        checked: &ChatBlobConnection,
    ) -> Result<ChatBlobConnection, StoreError> {
        self.chat_blob_connection(overrides, BlobConnectionUse::Bind(checked))
            .await?
            .ok_or(StoreError::Conflict)
    }

    async fn chat_blob_connection(
        &self,
        overrides: &BlobOverrides,
        purpose: BlobConnectionUse<'_>,
    ) -> Result<Option<ChatBlobConnection>, StoreError> {
        operation!(self, |connection, dialect| {
            let binding = lock_location!(connection, dialect);
            if binding.is_some() && matches!(purpose, BlobConnectionUse::InitialDeployment) {
                return Ok(None);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            let selection = base(row, &self.cipher)?
                .connection(overrides)
                .map_err(|_| StoreError::InvalidInput)?;
            let Some(selection) = selection else {
                if binding.is_some() {
                    return Err(StoreError::InvalidTransition);
                }
                return Ok(None);
            };
            if let BlobConnectionUse::Bind(checked) = purpose {
                if !selection.same_selection(checked) {
                    return Err(StoreError::Conflict);
                }
                if overrides.deployment_endpoint()?.as_ref() != Some(&selection.endpoint) {
                    return Err(StoreError::InvalidTransition);
                }
            }
            let digest = selection.location(&self.cipher)?;
            match binding {
                Some(existing) if existing.as_slice() == digest.as_bytes() => {}
                Some(_) => return Err(StoreError::InvalidTransition),
                None => {
                    #[derive(diesel::QueryableByName)]
                    struct Retained {
                        #[diesel(sql_type = Bool)]
                        found: bool,
                    }
                    let retained = diesel::sql_query(
                        "SELECT (EXISTS (SELECT 1 FROM chat_attachment_objects WHERE write_context IS NOT NULL)
                             OR EXISTS (SELECT 1 FROM chat_attachment_retirements WHERE write_context IS NOT NULL)) AS found",
                    )
                    .get_result::<Retained>(connection)
                    .await?;
                    if retained.found {
                        return Err(StoreError::InvalidTransition);
                    }
                    match purpose {
                        BlobConnectionUse::Inspect | BlobConnectionUse::InitialDeployment => {}
                        BlobConnectionUse::Bound => return Ok(None),
                        BlobConnectionUse::Bind(_) => {
                            diesel::sql_query(dialect.query(
                                "UPDATE chat_attachment_blob_binding SET location_digest=? WHERE singleton=1",
                            ))
                            .bind::<Binary, _>(digest.as_bytes().as_slice())
                            .execute(connection)
                            .await?;
                        }
                    }
                }
            }
            Ok(Some(selection))
        })
    }

    pub async fn admin_blob_settings<'a>(
        &self,
        actor: &SecretDigest,
        policy: impl Into<BlobAdminScope<'a>>,
        now: i64,
    ) -> Result<BlobSettingsView, StoreError> {
        let policy = policy.into();
        operation!(self, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            let binding = diesel::sql_query(
                "SELECT location_digest FROM chat_attachment_blob_binding WHERE singleton=1",
            )
            .get_result::<LocationBinding>(connection)
            .await?;
            Ok(base(row, &self.cipher)?.view(policy, binding.location_digest.is_some()))
        })
    }

    /// Patch the Admin base only. The caller owns deployment binding capture
    /// and must not expose this as a remote destination probe.
    pub async fn patch_blob_settings<'a>(
        &self,
        actor: &SecretDigest,
        expected_revision: i64,
        policy: impl Into<BlobAdminScope<'a>>,
        edits: &BTreeMap<BlobField, BlobEdit>,
        now: i64,
    ) -> Result<BlobSettingsView, StoreError> {
        let policy = policy.into();
        operation!(self, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            // Match the order used by checked binding and migration rollback.
            let binding = lock_location!(connection, dialect);
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            let mut draft = base(row, &self.cipher)?;
            if expected_revision != draft.revision {
                return Err(StoreError::Conflict);
            }
            if edits.is_empty() {
                return Ok(draft.view(policy, binding.is_some()));
            }
            for (&field, edit) in edits {
                if !policy.writable(&draft, field) {
                    return Err(StoreError::InvalidTransition);
                }
                match edit {
                    BlobEdit::Set(value) if !value.is_empty() && value.len() <= 8192 => {
                        draft.values.insert(field, StoredValue(value.clone()));
                        draft.changed.insert(field, now);
                    }
                    BlobEdit::Clear => {
                        draft.values.remove(&field);
                        draft.changed.remove(&field);
                    }
                    BlobEdit::Set(_) => return Err(StoreError::InvalidInput),
                }
            }
            draft
                .validate_fields(policy)
                .map_err(|_| StoreError::InvalidInput)?;
            if let Some(binding) = &binding {
                let location = draft
                    .location(policy.overrides, &self.cipher)?
                    .ok_or(StoreError::InvalidTransition)?;
                if binding.as_slice() != location.as_bytes() {
                    return Err(StoreError::InvalidTransition);
                }
            }
            let public: BTreeMap<_, _> = draft
                .values
                .iter()
                .filter(|(f, _)| !f.is_secret())
                .collect();
            let secrets: BTreeMap<_, _> =
                draft.values.iter().filter(|(f, _)| f.is_secret()).collect();
            let ciphertext = if secrets.is_empty() {
                None
            } else {
                let bytes = serde_json::to_vec(&secrets).map_err(|_| StoreError::Integrity)?;
                let plaintext = ExternalSecret::new(bytes)?;
                Some(
                    self.cipher
                        .protect_external(&secret_context()?, &plaintext)?,
                )
            };
            let public = serde_json::to_string(&public).map_err(|_| StoreError::Integrity)?;
            let metadata =
                serde_json::to_string(&draft.changed).map_err(|_| StoreError::Integrity)?;
            draft.revision = expected_revision
                .checked_add(1)
                .ok_or(StoreError::Integrity)?;
            let sql = if expected_revision == 0 {
                "INSERT INTO installation_settings(section,schema_version,public_payload,field_metadata,ciphertext,nonce,revision)
                 VALUES('BLOB_STORAGE',1,?,?,?,?,?) ON CONFLICT(section) DO NOTHING"
            } else {
                "UPDATE installation_settings SET public_payload=?,field_metadata=?,ciphertext=?,nonce=?,revision=?
                 WHERE section='BLOB_STORAGE' AND schema_version=1 AND revision=?"
            };
            let query = diesel::sql_query(dialect.query(sql))
                .bind::<Text, _>(public)
                .bind::<Text, _>(metadata)
                .bind::<Nullable<Binary>, _>(
                    ciphertext.as_ref().map(ExternalSecretEnvelope::ciphertext),
                )
                .bind::<Nullable<Binary>, _>(ciphertext.as_ref().map(|v| v.nonce().as_slice()))
                .bind::<BigInt, _>(draft.revision);
            let count = if expected_revision == 0 {
                query.execute(connection).await?
            } else {
                query
                    .bind::<BigInt, _>(expected_revision)
                    .execute(connection)
                    .await?
            };
            if count != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(draft.view(policy, binding.is_some()))
        })
    }
}
