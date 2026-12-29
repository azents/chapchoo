use crate::support;

use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{CredentialCipher, RootKey};
use chapchoo_persistence::{
    PreparationError, SQLITE_MIGRATIONS, Store, postgres_ready, prepare_postgres, prepare_sqlite,
    sqlite_ready,
};
use diesel::{Connection, connection::SimpleConnection};
use diesel_async::{AsyncPgConnection, async_connection_wrapper::AsyncConnectionWrapper};
use diesel_migrations::MigrationHarness;
use std::{error::Error, fs::OpenOptions, sync::Arc};

fn cipher(byte: u8) -> Result<CredentialCipher, Box<dyn Error + Send + Sync>> {
    Ok(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([byte; 32]),
    )?)?)
}

#[test]
fn sqlite_preparation_and_read_only_admission() -> Result<(), Box<dyn Error + Send + Sync>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("database?#%.sqlite");
    let original = Arc::new(cipher(1)?);
    let wrong = cipher(2)?;
    assert!(matches!(
        sqlite_ready(&path, &original),
        Err(PreparationError::Unprepared)
    ));
    assert!(!path.exists());
    prepare_sqlite(
        &path,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    sqlite_ready(&path, &original)?;
    let runtime = tokio::runtime::Runtime::new()?;
    let load_fingerprint = |path: &std::path::Path| {
        runtime.block_on(async {
            Store::connect_sqlite(path.to_path_buf(), original.clone())
                .await?
                .installation_fingerprint()
                .await
        })
    };
    let fingerprint = load_fingerprint(&path)?;
    prepare_sqlite(
        &path,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    assert_eq!(load_fingerprint(&path)?, fingerprint);
    let separate = directory.path().join("separate.sqlite");
    prepare_sqlite(
        &separate,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    assert_ne!(load_fingerprint(&separate)?, fingerprint);
    std::fs::copy(&path, &separate)?;
    assert_eq!(load_fingerprint(&separate)?, fingerprint);
    let before = std::fs::read(&path)?;
    assert!(matches!(
        sqlite_ready(&path, &wrong),
        Err(PreparationError::Key(_))
    ));
    assert!(matches!(
        prepare_sqlite(
            &path,
            &wrong,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US")
        ),
        Err(PreparationError::Key(_))
    ));
    assert_eq!(std::fs::read(&path)?, before);
    #[cfg(target_os = "macos")]
    let lock_path = path.with_added_extension("prepare.lock");
    #[cfg(not(target_os = "macos"))]
    let lock_path = &path;
    let lock = OpenOptions::new().read(true).write(true).open(lock_path)?;
    lock.try_lock()?;
    assert!(matches!(
        prepare_sqlite(
            &path,
            &original,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US")
        ),
        Err(PreparationError::Busy)
    ));
    #[cfg(target_os = "macos")]
    {
        let alias = directory.path().join("alias.sqlite");
        std::os::unix::fs::symlink(&path, &alias)?;
        assert!(matches!(
            prepare_sqlite(
                &alias,
                &original,
                chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
            ),
            Err(PreparationError::Busy)
        ));
    }
    drop(lock);
    prepare_sqlite(
        &path,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;

    let mut connection =
        diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid fixture path")?)?;
    connection.batch_execute("PRAGMA foreign_keys=ON")?;
    // The composite owner FK is deferred, but rejects an ownerless commit.
    connection.batch_execute(
        "INSERT INTO users(id,email_key,delivery_email,password_hash,is_admin,created_at,language,time_zone,region) VALUES(X'01900000000070008000000000000001','a@example.invalid','a@example.invalid','synthetic',0,0,'en','UTC','en-US')",
    )?;
    assert!(
        connection
            .transaction::<_, diesel::result::Error, _>(|connection| {
                connection.batch_execute(
                    "INSERT INTO teams(id,kind,name,handle,owner_user_id,created_at) VALUES(X'01900000000070008000000000000002','COLLABORATIVE','Team','team-a',X'01900000000070008000000000000001',0)",
                )
            })
            .is_err()
    );
    connection.transaction::<_, diesel::result::Error, _>(|connection| {
        connection.batch_execute(
            "INSERT INTO teams(id,kind,name,handle,owner_user_id,created_at) VALUES(X'01900000000070008000000000000002','COLLABORATIVE','Team','team-a',X'01900000000070008000000000000001',0);
             INSERT INTO memberships VALUES(X'01900000000070008000000000000002',X'01900000000070008000000000000001','MEMBER')",
        )
    })?;
    assert!(
        connection
            .transaction::<_, diesel::result::Error, _>(|connection| {
                connection.batch_execute(
                    "DELETE FROM memberships WHERE team_id=X'01900000000070008000000000000002'",
                )
            })
            .is_err()
    );
    assert!(
        connection
            .batch_execute("UPDATE memberships SET role='OWNER'")
            .is_err()
    );
    connection.batch_execute("DELETE FROM installation_key_binding")?;
    assert!(matches!(
        prepare_sqlite(
            &path,
            &original,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US")
        ),
        Err(PreparationError::MissingBinding)
    ));
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn sqlite_preparation_rejects_paths_without_a_unique_lock_identity()
-> Result<(), Box<dyn Error + Send + Sync>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("fresh.sqlite");
    let alias = directory.path().join("dangling.sqlite");
    let cipher = cipher(3)?;
    let prepare = |path: &std::path::Path| {
        prepare_sqlite(
            path,
            &cipher,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
        )
    };
    std::os::unix::fs::symlink(&path, &alias)?;
    assert!(matches!(prepare(&alias), Err(PreparationError::Unprepared)));
    assert!(!path.exists());

    let lock = path.with_added_extension("prepare.lock");
    std::os::unix::fs::symlink(&alias, &lock)?;
    assert!(matches!(prepare(&path), Err(PreparationError::File(_))));
    assert!(!path.exists());
    std::fs::remove_file(lock)?;

    prepare(&path)?;
    let hardlink = directory.path().join("linked.sqlite");
    std::fs::hard_link(&path, &hardlink)?;
    assert!(matches!(
        prepare(&hardlink),
        Err(PreparationError::Unprepared)
    ));
    Ok(())
}

#[test]
fn explicit_sqlite_preparation_resumes_before_first_key_binding()
-> Result<(), Box<dyn Error + Send + Sync>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("first-binding.sqlite");
    let mut connection =
        diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid fixture path")?)?;
    let pending = connection.pending_migrations(SQLITE_MIGRATIONS)?;
    connection
        .run_migrations(&pending[..8])
        .map_err(|error| format!("Fixture migration failed: {error}"))?;
    drop(connection);
    let original = cipher(1)?;
    assert!(sqlite_ready(&path, &original).is_err());
    prepare_sqlite(
        &path,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    sqlite_ready(&path, &original)?;
    Ok(())
}

#[test]
fn postgres_preparation_requires_real_disposable_database()
-> Result<(), Box<dyn Error + Send + Sync>> {
    // Mandatory integration prerequisite, never a skip counted as success.
    let _fixture = crate::support::POSTGRES_FIXTURE_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")?;
    let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let token = chapchoo_crypto::BearerSecret::generate()?;
    let suffix = token.digest().as_bytes()[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let schema = format!("preparation_test_{suffix}");
    connection.batch_execute(&format!("CREATE SCHEMA {schema}"))?;
    let separator = if base.contains('?') { '&' } else { '?' };
    let url = format!("{base}{separator}options=-csearch_path%3D{schema}");
    let result = postgres_preparation_in_schema(&url);
    let cleanup = connection.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"));
    support::combine(result, cleanup.map_err(Into::into)).map(|_| ())
}

fn postgres_preparation_in_schema(url: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
    let original = Arc::new(cipher(1)?);
    let wrong = cipher(2)?;
    assert!(matches!(
        postgres_ready(url, &original),
        Err(PreparationError::Unprepared)
    ));
    prepare_postgres(
        url,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    postgres_ready(url, &original)?;
    let runtime = tokio::runtime::Runtime::new()?;
    let load_fingerprint = || {
        runtime.block_on(async {
            Store::connect_postgres(url.to_owned(), original.clone())
                .await?
                .installation_fingerprint()
                .await
        })
    };
    let fingerprint = load_fingerprint()?;
    prepare_postgres(
        url,
        &original,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    assert_eq!(load_fingerprint()?, fingerprint);
    assert!(matches!(
        prepare_postgres(
            url,
            &wrong,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US")
        ),
        Err(PreparationError::Key(_))
    ));
    assert!(matches!(
        postgres_ready(url, &wrong),
        Err(PreparationError::Key(_))
    ));
    let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(url)?;
    connection.batch_execute(
        "INSERT INTO users(id,email_key,delivery_email,password_hash,is_admin,created_at,language,time_zone,region) VALUES('01900000000070008000000000000001'::uuid,'a@example.invalid','a@example.invalid','synthetic',FALSE,0,'en','UTC','en-US')",
    )?;
    assert!(
        connection
            .transaction::<_, diesel::result::Error, _>(|connection| {
                connection.batch_execute(
                    "INSERT INTO teams(id,kind,name,handle,owner_user_id,created_at) VALUES('01900000000070008000000000000002'::uuid,'COLLABORATIVE','Team','team-a','01900000000070008000000000000001'::uuid,0)",
                )
            })
            .is_err()
    );
    connection.transaction::<_, diesel::result::Error, _>(|connection| {
        connection.batch_execute(
            "INSERT INTO teams(id,kind,name,handle,owner_user_id,created_at) VALUES('01900000000070008000000000000002'::uuid,'COLLABORATIVE','Team','team-a','01900000000070008000000000000001'::uuid,0);
             INSERT INTO memberships VALUES('01900000000070008000000000000002'::uuid,'01900000000070008000000000000001'::uuid,'MEMBER')",
        )
    })?;
    assert!(
        connection
            .batch_execute("UPDATE memberships SET role='OWNER'")
            .is_err()
    );
    connection.batch_execute("DELETE FROM installation_identity")?;
    assert!(matches!(
        postgres_ready(url, &original),
        Err(PreparationError::InvalidFingerprint)
    ));
    assert!(matches!(
        prepare_postgres(
            url,
            &original,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US")
        ),
        Err(PreparationError::InvalidFingerprint)
    ));
    connection.batch_execute("DELETE FROM installation_key_binding")?;
    assert!(matches!(
        prepare_postgres(
            url,
            &original,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US")
        ),
        Err(PreparationError::MissingBinding)
    ));
    Ok(())
}
