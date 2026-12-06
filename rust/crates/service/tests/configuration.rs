use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{BearerSecret, CredentialCipher, RootKey};
use chapchoo_domain::{EmailAddress, Password};
use chapchoo_persistence::{
    SessionDaysEdit, SessionPolicyEdits, SessionPolicyOverrides, Store, StoreError, prepare_sqlite,
};
use chapchoo_service::{
    AcceptanceTime, AccountsConfig, AccountsService, DomainReason, PasswordCost, PasswordWork,
    SessionPolicy,
};
use std::{error::Error, sync::Arc};
use zeroize::Zeroizing;

type TestError = Box<dyn Error + Send + Sync>;

#[test]
fn accounts_read_current_saved_lifetimes_without_lifting_existing_absolute_caps()
-> Result<(), TestError> {
    const NOW: i64 = 1_800_000_000_000;
    const DAY: i64 = 86_400_000;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("lifetimes.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([1; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let store = Store::connect_sqlite(path, cipher).await?;
        let proof = BearerSecret::generate()?;
        let email = EmailAddress::parse("settings-admin@example.invalid")?;
        let env = SessionPolicyOverrides::default();
        let app = AccountsService::new(
            store.clone(),
            PasswordWork::new(1, PasswordCost::new(10)?)?,
            None,
            AccountsConfig {
                general_web_url: "http://localhost:3000".to_owned(),
                setup_proof: Some(proof.digest()),
                session_policy: SessionPolicy::default(),
            },
        )?
        .with_installation_session_policy(env);
        let first = app
            .initialize(
                &proof,
                email.clone(),
                Password::parse("Aa1!setting-fixture".to_owned())?,
                AcceptanceTime::Fixed(NOW),
                None,
            )
            .await?;
        assert_eq!(first.expires_at, NOW + 180 * DAY);
        let owner = first.token.digest();
        let edit = SessionPolicyEdits {
            validity: SessionDaysEdit::Set(10),
            absolute: SessionDaysEdit::Set(2),
        };
        let saved = store
            .patch_session_policy(&owner, env, 0, edit, NOW)
            .await?;
        assert_eq!(saved.revision, 1);
        for excessive in [
            SessionPolicyEdits {
                validity: SessionDaysEdit::Set(saved.max_days + 1),
                ..Default::default()
            },
            SessionPolicyEdits {
                absolute: SessionDaysEdit::Set(saved.max_days + 1),
                ..Default::default()
            },
        ] {
            assert!(matches!(
                store
                    .patch_session_policy(&owner, env, 1, excessive, NOW)
                    .await,
                Err(StoreError::InvalidInput)
            ));
        }
        assert_eq!(
            store.admin_session_policy(&owner, env, NOW).await?.revision,
            1
        );
        let overridden = SessionPolicyOverrides::from_days(Some(4), None)?;
        let view = store.admin_session_policy(&owner, overridden, NOW).await?;
        assert!(!view.validity.writable);
        assert_eq!(view.validity.effective_days, Some(4));
        assert_eq!(view.validity.saved_at, Some(NOW));
        assert!(matches!(
            store
                .patch_session_policy(&owner, overridden, 1, edit, NOW)
                .await,
            Err(StoreError::InvalidTransition)
        ));
        let login = app
            .password_login(
                &email,
                Zeroizing::new("Aa1!setting-fixture".to_owned()),
                AcceptanceTime::Fixed(NOW),
            )
            .await?;
        assert_eq!(login.expires_at, NOW + 2 * DAY);
        assert_eq!(login.absolute_expires_at, Some(NOW + 2 * DAY));
        let clear = SessionPolicyEdits {
            absolute: SessionDaysEdit::Clear,
            ..Default::default()
        };
        assert_eq!(
            store
                .patch_session_policy(&owner, env, 1, clear, NOW)
                .await?
                .revision,
            2
        );
        let later = app.renew(&login.token, NOW + DAY).await?;
        assert_eq!(later.expires_at, NOW + 2 * DAY);
        assert_eq!(later.absolute_expires_at, Some(NOW + 2 * DAY));
        let fresh = app
            .password_login(
                &email,
                Zeroizing::new("Aa1!setting-fixture".to_owned()),
                AcceptanceTime::Fixed(NOW + DAY),
            )
            .await?;
        assert_eq!(fresh.expires_at, NOW + 11 * DAY);
        assert_eq!(fresh.absolute_expires_at, None);
        Ok(())
    })
}

#[test]
fn origin_and_session_configuration_is_explicit_and_validated() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("configuration.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([1; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let store = Store::connect_sqlite(path, cipher).await?;
        let passwords = PasswordWork::new(1, PasswordCost::new(10)?)?;
        for url in [
            "http://localhost:3000",
            "http://127.0.0.1:3000",
            "http://[::1]:3000",
            "https://web.example.invalid/product",
        ] {
            let service = AccountsService::new(
                store.clone(),
                passwords.clone(),
                None,
                AccountsConfig {
                    general_web_url: url.to_owned(),
                    setup_proof: None,
                    session_policy: SessionPolicy::default(),
                },
            )?;
            assert!(!service.setup_status().await?);
        }
        for url in [
            "http://192.168.1.2",
            "http://example.invalid",
            "http://localhost.example.invalid",
            "https://user:password@example.invalid",
            "https://web.example.invalid?token=private",
            "https://web.example.invalid#private",
            "file:///private",
        ] {
            let result = AccountsService::new(
                store.clone(),
                passwords.clone(),
                None,
                AccountsConfig {
                    general_web_url: url.to_owned(),
                    setup_proof: None,
                    session_policy: SessionPolicy::default(),
                },
            );
            assert!(result.is_err_and(|error| error.reason() == DomainReason::InvalidInput));
        }
        let result = AccountsService::new(
            store,
            passwords,
            None,
            AccountsConfig {
                general_web_url: "http://localhost:3000".to_owned(),
                setup_proof: None,
                session_policy: SessionPolicy {
                    rotation_ms: 0,
                    ..Default::default()
                },
            },
        );
        assert!(result.is_err_and(|error| error.reason() == DomainReason::InvalidInput));
        Ok::<(), TestError>(())
    })
}
