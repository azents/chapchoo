use super::*;
use chapchoo_domain::SettingSource;
use chapchoo_persistence::{
    BlobAdminPolicy, BlobAdmission, BlobEdit, BlobField as F, BlobOverrides, ChatUploadScope,
    PendingS3Write,
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(diesel::QueryableByName)]
struct Persisted {
    #[diesel(sql_type = diesel::sql_types::Text)]
    public_payload: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    field_metadata: String,
    #[diesel(sql_type = Binary)]
    ciphertext: Vec<u8>,
}

const PERSISTED: &str = "SELECT public_payload,field_metadata,ciphertext FROM installation_settings WHERE section='BLOB_STORAGE'";

fn assert_persisted(row: Persisted) {
    assert!(!row.ciphertext.is_empty());
    assert!(!row.public_payload.contains("us-west-2"));
    for canary in [
        "environment-only-fixture",
        "synthetic-secret-key",
        "synthetic-access-key",
    ] {
        assert!(!row.public_payload.contains(canary));
        assert!(!row.field_metadata.contains(canary));
        assert!(
            !row.ciphertext
                .windows(canary.len())
                .any(|bytes| bytes == canary.as_bytes())
        );
    }
}

async fn exercise(store: &Store) -> Result<(), TestError> {
    let f = fixture(store).await?;
    let owner = f.owner.digest();
    let none = BlobOverrides::capture(|_| None);
    assert_eq!(none.deployment_endpoint()?, None);
    assert!(!store.bound_chat_blob_admission_available(&none).await?);
    assert_eq!(
        store
            .admin_blob_settings(&owner, &none, f.now)
            .await?
            .revision,
        0
    );
    assert!(matches!(
        store
            .admin_blob_settings(&f.other.digest(), &none, f.now)
            .await,
        Err(StoreError::Forbidden)
    ));
    let bootstrap = BTreeMap::from([
        (
            F::Endpoint,
            BlobEdit::Set("https://blob.example.invalid".into()),
        ),
        (F::Region, BlobEdit::Set("us-east-1".into())),
        (F::Bucket, BlobEdit::Set("chapchoo".into())),
        (F::Prefix, BlobEdit::Set("attachments".into())),
        (F::AccessKeyId, BlobEdit::Set("synthetic-access-key".into())),
        (
            F::SecretAccessKey,
            BlobEdit::Set("synthetic-secret-key".into()),
        ),
    ]);
    assert!(matches!(
        store
            .patch_blob_settings(&f.other.digest(), 0, &none, &bootstrap, f.now)
            .await,
        Err(StoreError::Forbidden)
    ));
    let saved = store
        .patch_blob_settings(&owner, 0, &none, &bootstrap, f.now)
        .await?;
    assert_eq!(saved.revision, 1);
    assert!(saved.connection_configured);
    assert!(!saved.location_bound);
    assert!(!format!("{saved:?}").contains("synthetic-"));
    // A persisted candidate is never deployment trust. A binding is either
    // valid or an error; an explicitly empty value must not authorize it.
    assert_eq!(none.deployment_endpoint()?, None);
    let no_endpoint =
        BlobOverrides::capture(|name| (name == F::Endpoint.environment()).then(Default::default));
    assert!(matches!(
        no_endpoint.deployment_endpoint(),
        Err(StoreError::InvalidInput)
    ));
    let trusted = BlobOverrides::capture(|name| {
        (name == F::Endpoint.environment()).then(|| "https://BLOB.example.invalid:443".into())
    });
    assert_eq!(
        trusted.deployment_endpoint()?,
        Some(url::Url::parse("https://blob.example.invalid/")?)
    );
    let present_empty =
        BlobOverrides::capture(|name| (name == F::Region.environment()).then(Default::default));
    let view = store
        .admin_blob_settings(&owner, &present_empty, f.now)
        .await?;
    assert_eq!(view.invalid, Some(F::Region));
    let region = view
        .fields
        .iter()
        .find(|field| field.field == F::Region)
        .ok_or("Missing region")?;
    assert_eq!(region.value, None);
    assert_eq!(region.saved_at, Some(f.now));
    assert_eq!(
        region.source,
        Some(SettingSource::Environment(F::Region.environment()))
    );
    assert!(!region.writable);
    let edits = BTreeMap::from([(F::Region, BlobEdit::Set("us-west-1".into()))]);
    assert!(matches!(
        store
            .patch_blob_settings(&owner, 1, &present_empty, &edits, f.now)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .patch_blob_settings(&owner, 0, &none, &edits, f.now)
            .await,
        Err(StoreError::Conflict)
    ));
    let region_override = BlobOverrides::capture(|name| {
        if name == F::Region.environment() {
            Some("us-west-2".into())
        } else if name == F::SecretAccessKey.environment() {
            Some("environment-only-fixture".into())
        } else {
            None
        }
    });
    let edits = BTreeMap::from([(F::Admission, BlobEdit::Set("false".into()))]);
    let updated = store
        .patch_blob_settings(&owner, 1, &region_override, &edits, f.now)
        .await?;
    assert_eq!(updated.revision, 2);
    assert!(updated.connection_configured);
    let view = store.admin_blob_settings(&owner, &none, f.now).await?;
    assert!(view.connection_configured);
    let region = view
        .fields
        .iter()
        .find(|field| field.field == F::Region)
        .ok_or("Missing region")?;
    assert_eq!(region.value.as_deref(), Some("us-east-1"));
    assert!(region.writable);
    let invalid_endpoint = BlobOverrides::capture(|name| {
        (name == F::Endpoint.environment())
            .then(|| "https://user:untrusted-fixture@blob.example.invalid".into())
    });
    let view = store
        .admin_blob_settings(&owner, &invalid_endpoint, f.now)
        .await?;
    assert_eq!(view.invalid, Some(F::Endpoint));
    assert!(!format!("{view:?}").contains("untrusted-fixture"));
    let selected = store
        .inspect_chat_blob_connection(&region_override)
        .await?
        .ok_or("Missing effective storage")?;
    assert_eq!(selected.region, "us-west-2");
    assert_eq!(
        selected.secret_access_key.as_str(),
        "environment-only-fixture"
    );
    let saved = store
        .inspect_chat_blob_connection(&none)
        .await?
        .ok_or("Missing saved storage")?;
    assert_eq!(saved.secret_access_key.as_str(), "synthetic-secret-key");
    assert_eq!(saved.region, "us-east-1");
    assert!(
        store
            .resolve_bound_chat_blob_connection(&none)
            .await?
            .is_none()
    );
    let other_prefix = BlobOverrides::capture(|name| {
        (name == F::Prefix.environment()).then(|| "different-namespace".into())
    });
    // Neither an inspection nor a stale check freezes an unused namespace.
    assert!(matches!(
        store
            .bind_checked_chat_blob_connection(&none, &selected)
            .await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(
        store
            .inspect_chat_blob_connection(&other_prefix)
            .await?
            .ok_or("Expected unbound candidate")?
            .prefix,
        "different-namespace"
    );
    assert!(matches!(
        store.bind_checked_chat_blob_connection(&none, &saved).await,
        Err(StoreError::InvalidTransition)
    ));
    let deployment = BlobOverrides::capture(|name| {
        let value = match F::ALL
            .into_iter()
            .find(|field| field.environment() == name)?
        {
            F::Endpoint => "https://blob.example.invalid",
            F::Region => "us-east-1",
            F::Bucket => "chapchoo",
            F::Prefix => "attachments",
            F::AccessKeyId => "synthetic-access-key",
            F::SecretAccessKey => "synthetic-secret-key",
            F::Admission => "false",
            F::SessionToken => return None,
        };
        Some(value.into())
    });
    assert!(
        store
            .initial_deployment_chat_blob_connection(&trusted)
            .await?
            .is_none()
    );
    assert!(
        !store
            .initial_deployment_chat_blob_connection(&deployment)
            .await?
            .ok_or("Missing deployment candidate")?
            .admission
    );
    assert!(
        store
            .resolve_bound_chat_blob_connection(&deployment)
            .await?
            .is_none()
    );
    let input = store
        .accept_conversation_input(
            &owner,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: None,
                request_id: "blob-grant-fixture".into(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Fixture".into())?,
            },
            f.now,
        )
        .await?;
    let scope = ChatUploadScope {
        agent_id: &f.agent.id,
        conversation_id: &input.conversation_id,
    };
    let legacy = store
        .reserve_pending_s3_upload(
            &owner,
            &scope,
            "legacy-fixture.bin",
            std::time::Duration::from_secs(30),
        )
        .await?;
    assert!(matches!(
        store
            .initial_deployment_chat_blob_connection(&deployment)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .bind_checked_chat_blob_connection(&trusted, &saved)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store.abandon_unissued_s3_upload(&legacy).await?;
    assert!(matches!(
        store
            .bind_checked_chat_blob_connection(&trusted, &saved)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let retirement = store
        .chat_object_retirements(1)
        .await?
        .pop()
        .ok_or("Missing fixture retirement")?;
    assert!(matches!(
        retirement.s3_write(),
        Some(PendingS3Write::Reserved)
    ));
    store
        .acknowledge_chat_object_retirement(&retirement)
        .await?;
    store
        .bind_checked_chat_blob_connection(&trusted, &saved)
        .await?;
    let from_admin_only = store.admin_blob_settings(&owner, &none, f.now).await?;
    assert_eq!(from_admin_only.revision, 2);
    assert!(from_admin_only.location_bound);
    assert!(
        store
            .initial_deployment_chat_blob_connection(&deployment)
            .await?
            .is_none()
    );
    let bound = store
        .resolve_bound_chat_blob_connection(&none)
        .await?
        .ok_or("Expected bound storage even with admission off")?;
    assert!(!bound.admission);
    assert!(!store.bound_chat_blob_admission_available(&trusted).await?);
    assert_eq!(bound.prefix, saved.prefix);
    assert!(matches!(
        store.inspect_chat_blob_connection(&other_prefix).await,
        Err(StoreError::InvalidTransition)
    ));
    let relocation = BTreeMap::from([(F::Bucket, BlobEdit::Set("other-bucket".into()))]);
    assert!(matches!(
        store
            .patch_blob_settings(&owner, 2, &none, &relocation, f.now)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let token = BTreeMap::from([(
        F::SessionToken,
        BlobEdit::Set("synthetic-temporary-token".into()),
    )]);
    let projected = Arc::new(BlobOverrides::capture(|_| None));
    let admin_owned = BlobAdminPolicy::split(projected.clone(), Some(""));
    for declaration in [
        None,
        Some("not-an-environment-field"),
        Some("CHAPCHOO_ATTACHMENT_S3_SESSION_TOKEN?"),
    ] {
        let locked = BlobAdminPolicy::split(projected.clone(), declaration);
        let view = store.admin_blob_settings(&owner, &locked, f.now).await?;
        let item = view
            .fields
            .iter()
            .find(|item| item.field == F::SessionToken)
            .ok_or("Missing session token projection")?;
        assert_eq!(item.source, None);
        assert!(!item.writable && !item.configured && item.value.is_none());
        assert!(view.location_bound);
        assert!(matches!(
            store
                .patch_blob_settings(&owner, 2, &locked, &token, f.now)
                .await,
            Err(StoreError::InvalidTransition)
        ));
    }
    assert_eq!(
        store
            .patch_blob_settings(&owner, 2, &admin_owned, &token, f.now)
            .await?
            .revision,
        3
    );
    let rotated = store
        .resolve_bound_chat_blob_connection(&none)
        .await?
        .ok_or("Expected rotated connection")?;
    assert_eq!(
        rotated.session_token.as_deref().map(String::as_str),
        Some("synthetic-temporary-token")
    );
    assert!(bound.session_token.is_none());
    let clear = BTreeMap::from([(F::SessionToken, BlobEdit::Clear)]);
    assert_eq!(
        store
            .patch_blob_settings(&owner, 3, &admin_owned, &clear, f.now)
            .await?
            .revision,
        4
    );
    assert!(
        store
            .inspect_chat_blob_connection(&none)
            .await?
            .ok_or("Missing saved storage")?
            .session_token
            .is_none()
    );
    store
        .grant_administrator(&EmailAddress::parse("conversation1@example.invalid")?)
        .await?;
    let other = f.other.digest();
    let left = BTreeMap::from([(F::Region, BlobEdit::Set("us-east-2".into()))]);
    let right = BTreeMap::from([(F::Region, BlobEdit::Set("us-west-1".into()))]);
    let (first, second) = tokio::join!(
        store.patch_blob_settings(&owner, 4, &none, &left, f.now),
        store.patch_blob_settings(&other, 4, &none, &right, f.now),
    );
    let winner = match (first, second) {
        (Ok(view), Err(StoreError::Conflict)) if view.revision == 5 => "us-east-2",
        (Err(StoreError::Conflict), Ok(view)) if view.revision == 5 => "us-west-1",
        _ => return Err("Exactly one competing revision must commit".into()),
    };
    let final_selection = store
        .inspect_chat_blob_connection(&none)
        .await?
        .ok_or("Missing committed connection")?;
    assert_eq!(final_selection.region, winner);
    store
        .patch_blob_settings(
            &owner,
            5,
            &trusted,
            &BTreeMap::from([(F::Admission, BlobEdit::Set("true".into()))]),
            f.now,
        )
        .await?;
    assert!(store.bound_chat_blob_admission_available(&trusted).await?);
    assert!(!store.bound_chat_blob_admission_available(&none).await?);
    let invalid_region = BlobOverrides::capture(|name| {
        if name == F::Endpoint.environment() {
            Some("https://blob.example.invalid".into())
        } else if name == F::Region.environment() {
            Some(Default::default())
        } else {
            None
        }
    });
    assert!(
        !store
            .bound_chat_blob_admission_available(&invalid_region)
            .await?
    );
    let selected = store
        .resolve_bound_chat_blob_connection(&trusted)
        .await?
        .ok_or("Expected bound connection")?;
    let grant = BlobAdmission {
        overrides: &trusted,
        selection: &selected,
    };
    // A valid Blob grant can reserve private draft storage. It grants no
    // permission to deliver that file to the unqualified Kubernetes target.
    store
        .reserve_checked_pending_s3_upload(
            &owner,
            &scope,
            "unsupported-target.bin",
            std::time::Duration::from_secs(30),
            &grant,
        )
        .await?;
    assert!(
        !store
            .hosted_chat_attachment_target(&owner, scope.agent_id)
            .await?
    );
    Ok(())
}

#[test]
fn sqlite_blob_settings_preserve_base_and_hide_credentials() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("settings.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let store = Store::connect_sqlite(path.clone(), cipher).await?;
        exercise(&store).await
    })?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    assert_persisted(diesel::sql_query(PERSISTED).get_result(&mut connection)?);
    Ok(())
}

#[test]
fn postgres_blob_settings_preserve_base_and_hide_credentials() -> Result<(), TestError> {
    let _lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let schema = format!("blob_settings_{}", std::process::id());
    control.batch_execute(&format!("CREATE SCHEMA {schema}"))?;
    let separator = if base.contains('?') { '&' } else { '?' };
    let url = format!("{base}{separator}options=-csearch_path%3D{schema}");
    let result = (|| -> Result<(), TestError> {
        let cipher = cipher()?;
        prepare_postgres(
            &url,
            &cipher,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
        )?;
        tokio::runtime::Runtime::new()?.block_on(async {
            let store = Store::connect_postgres(url.clone(), cipher).await?;
            exercise(&store).await
        })?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        assert_persisted(diesel::sql_query(PERSISTED).get_result(&mut connection)?);
        Ok(())
    })();
    crate::support::combine(
        result,
        control
            .batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
            .map_err(Into::into),
    )?;
    Ok(())
}
