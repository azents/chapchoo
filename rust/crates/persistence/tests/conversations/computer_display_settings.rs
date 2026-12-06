use super::*;
use chapchoo_domain::SettingSource;
use chapchoo_persistence::{
    ComputerDisplayOverrides, DEFAULT_START_DELAY_MS, START_DELAY_ENV, StartDelayEdit,
};

async fn exercise(store: &Store) -> Result<(), TestError> {
    let f = fixture(store).await?;
    let actor = f.owner.digest();
    let none = ComputerDisplayOverrides::default();
    assert!(ComputerDisplayOverrides::from_milliseconds(Some(0)).is_err());
    assert_eq!(
        store.effective_start_delay_ms(none).await?,
        DEFAULT_START_DELAY_MS
    );
    assert!(matches!(
        store
            .patch_computer_display_settings(
                &f.other.digest(),
                none,
                0,
                StartDelayEdit::Set(100),
                f.now,
            )
            .await,
        Err(StoreError::Forbidden)
    ));
    assert!(matches!(
        store
            .patch_computer_display_settings(&actor, none, 0, StartDelayEdit::Set(-1), f.now)
            .await,
        Err(StoreError::InvalidInput)
    ));
    let (a, b) = tokio::join!(
        store.patch_computer_display_settings(&actor, none, 0, StartDelayEdit::Set(100), f.now),
        store.patch_computer_display_settings(&actor, none, 0, StartDelayEdit::Set(200), f.now),
    );
    let saved = match (a, b) {
        (Ok(value), Err(StoreError::Conflict)) | (Err(StoreError::Conflict), Ok(value)) => value,
        _ => return Err("Exactly one revision must be saved".into()),
    };
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.source, SettingSource::Admin);
    assert_eq!(
        store.effective_start_delay_ms(none).await?,
        saved.start_delay_ms
    );
    let env = ComputerDisplayOverrides::from_milliseconds(Some(999))?;
    let shadowed = store
        .admin_computer_display_settings(&actor, env, f.now)
        .await?;
    assert_eq!(shadowed.source, SettingSource::Environment(START_DELAY_ENV));
    assert_eq!(shadowed.saved_at, Some(f.now));
    assert!(!shadowed.writable);
    assert_eq!(store.effective_start_delay_ms(env).await?, 999);
    assert!(matches!(
        store
            .patch_computer_display_settings(&actor, env, 1, StartDelayEdit::Clear, f.now)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(
        store.effective_start_delay_ms(none).await?,
        saved.start_delay_ms
    );
    let cleared = store
        .patch_computer_display_settings(&actor, none, 1, StartDelayEdit::Clear, f.now)
        .await?;
    assert_eq!(cleared.revision, 2);
    assert_eq!(cleared.source, SettingSource::Unset);
    assert_eq!(cleared.saved_at, None);
    assert_eq!(
        store.effective_start_delay_ms(none).await?,
        DEFAULT_START_DELAY_MS
    );
    Ok(())
}

#[test]
fn sqlite_computer_start_delay_uses_live_installation_settings() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("computer-display.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let store = Store::connect_sqlite(path, cipher).await?;
        exercise(&store).await
    })
}

#[test]
fn postgres_computer_start_delay_uses_live_installation_settings() -> Result<(), TestError> {
    let _lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let schema = format!("computer_display_settings_{}", std::process::id());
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
            let store = Store::connect_postgres(url, cipher).await?;
            exercise(&store).await
        })
    })();
    crate::support::combine(
        result,
        control
            .batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
            .map_err(Into::into),
    )?;
    Ok(())
}
