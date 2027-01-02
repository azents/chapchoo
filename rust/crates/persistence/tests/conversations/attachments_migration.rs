use super::*;
use diesel::migration::MigrationSource;
use diesel::sql_types::{BigInt, Nullable, Text};

#[derive(Debug, PartialEq, Eq, diesel::QueryableByName)]
struct OwnedObject {
    #[diesel(sql_type = Text)]
    object_key: String,
    #[diesel(sql_type = Text)]
    namespace: String,
    #[diesel(sql_type = BigInt)]
    write_started_at: i64,
    #[diesel(sql_type = Nullable<BigInt>)]
    completed_at: Option<i64>,
    #[diesel(sql_type = Nullable<Text>)]
    write_context: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    n: i64,
}

macro_rules! assert_ownership {
    ($connection:expr, $migrations:expr, $key:literal, $digest:literal, $fresh:literal, $spare:literal, $sqlite:literal) => {{
        let connection = &mut *$connection;
        connection.batch_execute(concat!(
            "INSERT INTO chat_kubernetes_pinned_mounts(computer_id,provider_id,pvc_uid,bound_volume,storage_class,ext4_root)
             SELECT c.id,c.provider_id,'fixture-claim','fixture-volume','fixture-class',substr(",
            $digest,
            ",1,20) FROM computers c JOIN agents a ON a.computer_id=c.id WHERE a.handle='chat-fixture'"
        ))?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000075");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000074");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000073");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000072");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000071");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000070");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000069");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000068");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000067");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000066");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000065");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000064");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000063");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000062");        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000061");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000060");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000059");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000058");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000057");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000056");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000055");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000054");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000053");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000052");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000051");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000050");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000049");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000048");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000047");
        // Recreate the preceding release's migration set (46 applied, 45
        // absent) without discarding its retained mount evidence.
        let display = $migrations
            .migrations()?
            .into_iter()
            .find(|migration| migration.name().version().to_string() == "00000000000045")
            .ok_or("Missing start-delay migration")?;
        let standalone = $migrations
            .migrations()?
            .into_iter()
            .find(|migration| migration.name().version().to_string() == "00000000000047")
            .ok_or("Missing Standalone migration")?;
        let boot_proof = $migrations
            .migrations()?
            .into_iter()
            .find(|migration| migration.name().version().to_string() == "00000000000048")
            .ok_or("Missing Standalone boot proof migration")?;
        let model_shape = $migrations
            .migrations()?
            .into_iter()
            .find(|migration| migration.name().version().to_string() == "00000000000049")
            .ok_or("Missing advertised model options migration")?;
        let mac_host = $migrations
            .migrations()?
            .into_iter()
            .find(|migration| migration.name().version().to_string() == "00000000000050")
            .ok_or("Missing Mac Agent host migration")?;
        connection.revert_migration(display.as_ref())?;
        assert_eq!(
            connection.run_pending_migrations($migrations)?.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [display.name().version().to_string(), standalone.name().version().to_string(), boot_proof.name().version().to_string(), model_shape.name().version().to_string(), mac_host.name().version().to_string(), "00000000000051".to_owned(), "00000000000052".to_owned(), "00000000000053".to_owned(), "00000000000054".to_owned(), "00000000000055".to_owned(), "00000000000056".to_owned(), "00000000000057".to_owned(), "00000000000058".to_owned(), "00000000000059".to_owned(), "00000000000060".to_owned(), "00000000000061".to_owned(), "00000000000062".to_owned(), "00000000000063".to_owned(), "00000000000064".to_owned(), "00000000000065".to_owned(), "00000000000066".to_owned(), "00000000000067".to_owned(), "00000000000068".to_owned(), "00000000000069".to_owned(), "00000000000070".to_owned(), "00000000000071".to_owned(), "00000000000072".to_owned(), "00000000000073".to_owned(), "00000000000074".to_owned(), "00000000000075".to_owned()],
            "An already-applied mount migration must not hide a pending start-delay migration"
        );
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000075");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000074");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000073");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000072");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000071");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000070");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000069");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000068");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000067");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000066");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000065");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000064");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000063");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000062");        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000061");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000060");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000059");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000058");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000057");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000056");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000055");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000054");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000053");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000052");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000051");
        connection.revert_migration(mac_host.as_ref())?;
        connection.revert_migration(model_shape.as_ref())?;
        connection.revert_migration(boot_proof.as_ref())?;
        connection.revert_migration(standalone.as_ref())?;
        for quarantined in [false, true] {
            if quarantined {
                connection.batch_execute("UPDATE chat_kubernetes_pinned_mounts SET quarantined=TRUE")?;
            }
            assert!(connection.revert_last_migration($migrations).is_err());
            let count = diesel::sql_query(
                "SELECT CAST(count(*) AS BIGINT) AS n FROM chat_kubernetes_pinned_mounts WHERE pvc_uid='fixture-claim'"
            ).get_result::<Count>(connection)?;
            assert_eq!(count.n, 1, "Unsafe downgrade erased retained mount evidence");
        }
        connection.batch_execute("DELETE FROM chat_kubernetes_pinned_mounts")?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000046");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000045");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000044");
        let session_row =
            "SELECT CAST(count(*) AS BIGINT) AS n FROM installation_settings
             WHERE section='SESSION_POLICY' AND schema_version=1 AND revision=7
               AND public_payload='{\"validity\":90}' AND field_metadata='{\"validity\":123}'
               AND ciphertext IS NULL AND nonce IS NULL";
        connection.batch_execute(
            "INSERT INTO installation_settings(section,schema_version,revision,public_payload,field_metadata)
             VALUES ('SESSION_POLICY',1,7,'{\"validity\":90}','{\"validity\":123}')"
        )?;
        connection.run_pending_migrations($migrations)?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000075");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000074");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000073");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000072");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000071");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000070");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000069");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000068");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000067");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000066");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000065");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000064");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000063");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000062");        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000061");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000060");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000059");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000058");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000057");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000056");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000055");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000054");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000053");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000052");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000051");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000050");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000049");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000048");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000047");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000046");
        assert_eq!(diesel::sql_query(session_row).get_result::<Count>(connection)?.n, 1);
        connection.batch_execute(
            "INSERT INTO installation_settings(section,schema_version,revision,public_payload,field_metadata)
             VALUES ('BLOB_STORAGE',1,1,'{}','{}')"
        )?;
        connection.batch_execute(
            "INSERT INTO installation_settings(section,schema_version,revision,public_payload,field_metadata)
             VALUES ('COMPUTER_DISPLAY',1,1,'{\"start_delay_ms\":1500}','{\"start_delay_saved_at\":123}')"
        )?;
        assert!(connection.revert_last_migration($migrations).is_err());
        assert_eq!(diesel::sql_query(
            "SELECT CAST(count(*) AS BIGINT) AS n FROM installation_settings
             WHERE section='COMPUTER_DISPLAY' AND revision=1
                 AND public_payload='{\"start_delay_ms\":1500}' AND field_metadata='{\"start_delay_saved_at\":123}'"
        ).get_result::<Count>(connection)?.n, 1);
        connection.batch_execute("DELETE FROM installation_settings WHERE section='COMPUTER_DISPLAY'")?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000045");
        assert_eq!(diesel::sql_query(session_row).get_result::<Count>(connection)?.n, 1);
        assert!(connection.revert_last_migration($migrations).is_err());
        let count = diesel::sql_query(
            "SELECT CAST(count(*) AS BIGINT) AS n FROM installation_settings WHERE section='BLOB_STORAGE' AND revision=1"
        ).get_result::<Count>(connection)?;
        assert_eq!(count.n, 1);
        connection.batch_execute("DELETE FROM installation_settings WHERE section='BLOB_STORAGE'")?;
        connection.batch_execute(concat!(
            "UPDATE chat_attachment_blob_binding SET location_digest=", $digest, " WHERE singleton=1"
        ))?;
        assert!(connection.revert_last_migration($migrations).is_err());
        connection.batch_execute("UPDATE chat_attachment_blob_binding SET location_digest=NULL WHERE singleton=1")?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000044");
        assert_eq!(diesel::sql_query(session_row).get_result::<Count>(connection)?.n, 1);
        connection.batch_execute("DELETE FROM installation_settings WHERE section='SESSION_POLICY'")?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000043");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000042");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000041");
        connection.batch_execute(
            "INSERT INTO conversations(id,agent_id,source_state,created_at)
             SELECT id,id,'NOT_STARTED',1000 FROM agents WHERE handle='chat-fixture';
             INSERT INTO conversations(id,agent_id,source_state,created_at)
             SELECT computer_id,id,'NOT_STARTED',1000 FROM agents WHERE handle='chat-fixture';
             INSERT INTO conversation_inputs(id,conversation_id,request_id,submitted_text,accepted_at)
             SELECT id,id,'attachment-fixture','A text body',1000 FROM agents WHERE handle='chat-fixture';
             INSERT INTO conversation_messages(id,conversation_id,role,body,receipt_order,received_at)
             SELECT id,id,'AGENT','Receipt remains independent',1,1000 FROM agents WHERE handle='chat-fixture';",
        )?;
        connection.batch_execute("UPDATE chat_attachment_limits SET attachment_count=9")?;
        assert!(connection.revert_last_migration($migrations).is_err());
        connection.batch_execute("UPDATE chat_attachment_limits SET attachment_count=10")?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000040");
        let text_rows = diesel::sql_query(
            "SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_inputs i JOIN conversation_messages m ON m.conversation_id=i.conversation_id WHERE i.submitted_text='A text body' AND m.body='Receipt remains independent'"
        ).get_result::<Count>(connection)?;
        assert_eq!(text_rows.n, 1);
        connection.run_pending_migrations($migrations)?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000075");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000074");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000073");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000072");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000071");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000070");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000069");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000068");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000067");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000066");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000065");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000064");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000063");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000062");        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000061");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000060");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000059");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000058");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000057");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000056");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000055");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000054");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000053");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000052");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000051");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000050");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000049");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000048");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000047");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000046");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000045");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000044");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000043");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000042");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000041");

        assert!(connection.batch_execute(
            "INSERT INTO chat_attachments(id,conversation_id,message_id,ordinal,display_name)
             SELECT id,computer_id,id,0,'wrong-scope.txt' FROM agents WHERE handle='chat-fixture'"
        ).is_err());
        connection.batch_execute(
            "INSERT INTO chat_attachments(id,conversation_id,uploader_user_id,input_id,ordinal,display_name)
             SELECT id,id,owner_user_id,id,0,'pending.txt' FROM agents WHERE handle='chat-fixture';
             INSERT INTO chat_attachments(id,conversation_id,message_id,ordinal,display_name)
             SELECT computer_id,id,id,0,'receipt.png' FROM agents WHERE handle='chat-fixture';
             INSERT INTO chat_attachments(id,conversation_id,display_name)
             SELECT owner_user_id,id,'unpublished.png' FROM agents WHERE handle='chat-fixture';",
        )?;
        assert!(connection.batch_execute(concat!(
            "INSERT INTO chat_attachments(id,conversation_id,message_id,ordinal,display_name)
             SELECT ", $fresh, ",id,id,0,'duplicate-slot.txt' FROM agents WHERE handle='chat-fixture'"
        )).is_err());
        connection.run_pending_migrations($migrations)?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000075");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000074");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000073");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000072");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000071");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000070");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000069");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000068");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000067");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000066");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000065");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000064");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000063");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000062");        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000061");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000060");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000059");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000058");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000057");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000056");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000055");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000054");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000053");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000052");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000051");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000050");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000049");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000048");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000047");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000046");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000045");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000044");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000043");
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000042");
        let insert_original = concat!(
            "INSERT INTO chat_attachment_originals
                (attachment_id,message_id,computer_id,original_path,identity_kind,volume_identity,file_identity)
             SELECT computer_id,id,computer_id,'/fixture/receipt.png','fixture-only',", $digest, ",", $digest,
            " FROM agents WHERE handle='chat-fixture'"
        );
        // Reject pending attachments, unrelated Computers and an unbounded or
        // absent identity. Fixture bytes prove ownership, not actual identity.
        for invalid in [
            insert_original.replace("SELECT computer_id,id,computer_id", "SELECT id,id,computer_id"),
            insert_original.replace("SELECT computer_id,id,computer_id", "SELECT computer_id,id,id"),
            insert_original.replace("'/fixture/receipt.png'", "'relative.png'"),
            insert_original.replace($digest, "NULL"),
        ] {
            assert!(connection.batch_execute(&invalid).is_err(), "{invalid}");
        }
        connection.batch_execute(insert_original)?;
        assert!(connection.batch_execute(insert_original).is_err());
        assert!(connection.batch_execute("UPDATE chat_attachment_originals SET original_path='/replacement.png'").is_err());
        if $sqlite {
            connection.batch_execute("PRAGMA recursive_triggers=OFF")?;
            let replace = insert_original.replace("INSERT INTO", "INSERT OR REPLACE INTO")
                .replace("/fixture/receipt.png", "/replacement.png");
            assert!(connection.batch_execute(&replace).is_err());
        }
        assert!(connection.revert_last_migration($migrations).is_err());
        connection.batch_execute("BEGIN; DELETE FROM conversation_messages WHERE body='Receipt remains independent'")?;
        assert_eq!(diesel::sql_query("SELECT CAST(count(*) AS BIGINT) AS n FROM chat_attachment_originals").get_result::<Count>(connection)?.n, 0);
        connection.batch_execute("ROLLBACK")?;
        assert_eq!(diesel::sql_query("SELECT CAST(count(*) AS BIGINT) AS n FROM chat_attachment_originals WHERE original_path='/fixture/receipt.png'").get_result::<Count>(connection)?.n, 1);
        connection.batch_execute("DELETE FROM chat_attachment_originals")?;
        assert_eq!(connection.revert_last_migration($migrations)?.to_string(), "00000000000041");

        assert!(connection.batch_execute(concat!(
            "INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at)
             SELECT ", $fresh, ",owner_user_id,'PENDING',1005 FROM agents WHERE handle='chat-fixture'"
        )).is_err());
        connection.batch_execute(concat!(
            "INSERT INTO chat_attachments(id,conversation_id,uploader_user_id,display_name)
             SELECT ", $fresh, ",computer_id,owner_user_id,'fresh upload.txt' FROM agents WHERE handle='chat-fixture';
             INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at,write_context)
             SELECT id,id,'PENDING',1000,'pending fixture' FROM agents WHERE handle='chat-fixture';
             INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at,write_context,completed_at,size_bytes,sha256)
             SELECT computer_id,computer_id,'PREVIEW',1002,'preview fixture',1004,0,", $digest, " FROM agents WHERE handle='chat-fixture';
             INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at)
             SELECT owner_user_id,owner_user_id,'PREVIEW',1003 FROM agents WHERE handle='chat-fixture';"
        ))?;
        for forbidden in [
            "UPDATE chat_attachment_objects SET namespace='PREVIEW' WHERE namespace='PENDING'",
            concat!("UPDATE chat_attachment_objects SET object_id=", $fresh, " WHERE namespace='PENDING'"),
            concat!("UPDATE chat_attachment_objects SET attachment_id=", $fresh, " WHERE namespace='PENDING'"),
            "UPDATE chat_attachments SET conversation_id=(SELECT computer_id FROM agents WHERE handle='chat-fixture'),message_id=NULL,ordinal=NULL WHERE display_name='receipt.png'",
            "UPDATE chat_attachments SET uploader_user_id=NULL WHERE display_name='pending.txt'",
        ] {
            assert!(connection.batch_execute(forbidden).is_err(), "{forbidden}");
        }
        assert!(connection.revert_last_migration($migrations).is_err());
        let retired = concat!("SELECT ", $key, " AS object_key,namespace,write_started_at,completed_at,write_context FROM chat_attachment_retirements ORDER BY write_started_at");
        let live = concat!("SELECT ", $key, " AS object_key,namespace,write_started_at,completed_at,write_context FROM chat_attachment_objects ORDER BY write_started_at");
        let originals = diesel::sql_query(live).load::<OwnedObject>(connection)?;
        let [pending, preview, unfinished] = originals.as_slice() else {
            return Err("Missing fixture object".into());
        };
        if $sqlite {
            connection.batch_execute("PRAGMA recursive_triggers=OFF")?;
            assert!(connection.batch_execute(
                "INSERT OR REPLACE INTO chat_attachments(id,conversation_id,display_name)
                 SELECT id,computer_id,'wrong-scope.txt' FROM agents WHERE handle='chat-fixture'"
            ).is_err());
            assert!(connection.batch_execute(concat!(
                "INSERT OR REPLACE INTO chat_attachments(id,conversation_id,message_id,ordinal,display_name)
                 SELECT ", $spare, ",id,id,0,'wrong-slot.txt' FROM agents WHERE handle='chat-fixture'"
            )).is_err());
            connection.batch_execute(concat!(
                "INSERT INTO chat_attachments(id,conversation_id,uploader_user_id,display_name)
                 SELECT ", $spare, ",id,owner_user_id,'same conversation.txt' FROM agents WHERE handle='chat-fixture'"
            ))?;
            assert!(connection.batch_execute(concat!(
                "UPDATE OR REPLACE chat_attachments SET input_id=(SELECT id FROM agents WHERE handle='chat-fixture'),ordinal=0 WHERE id=", $spare
            )).is_err());
            assert!(connection.batch_execute(concat!(
                "INSERT OR REPLACE INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at)
                 SELECT ", $fresh, ",id,'PENDING',1005 FROM agents WHERE handle='chat-fixture'"
            )).is_err());
            assert!(connection.batch_execute(concat!(
                "INSERT OR REPLACE INTO chat_attachment_objects(rowid,object_id,attachment_id,namespace,write_started_at)
                 VALUES(1,", $fresh, ",", $fresh, ",'PENDING',1005)"
            )).is_err());
            assert!(diesel::sql_query(retired).load::<OwnedObject>(connection)?.is_empty());
            assert_eq!(diesel::sql_query(live).load::<OwnedObject>(connection)?, originals);
        }
        assert_eq!(pending.namespace, "PENDING");
        assert_eq!(pending.write_started_at, 1000);
        assert_eq!(pending.completed_at, None);
        assert_eq!(preview.namespace, "PREVIEW");
        assert_eq!(preview.completed_at, Some(1004));
        assert_eq!(unfinished.completed_at, None);

        connection.batch_execute("BEGIN; DELETE FROM conversation_inputs WHERE request_id='attachment-fixture'")?;
        assert_eq!(&diesel::sql_query(retired).get_result::<OwnedObject>(connection)?, pending);
        connection.batch_execute("ROLLBACK")?;
        assert!(diesel::sql_query(retired).load::<OwnedObject>(connection)?.is_empty());
        assert_eq!(diesel::sql_query(live).load::<OwnedObject>(connection)?, originals);
        connection.batch_execute("DELETE FROM conversation_inputs WHERE request_id='attachment-fixture'")?;
        assert_eq!(&diesel::sql_query(retired).get_result::<OwnedObject>(connection)?, pending);
        assert!(connection.batch_execute(
            "UPDATE chat_attachment_retirements SET namespace='PREVIEW' WHERE namespace='PENDING'"
        ).is_err());
        assert!(connection.batch_execute(concat!(
            "UPDATE chat_attachment_retirements SET object_id=", $fresh, " WHERE namespace='PENDING'"
        )).is_err());
        if $sqlite {
            assert!(connection.batch_execute(
                "INSERT OR REPLACE INTO chat_attachment_retirements(object_id,namespace,write_started_at)
                 SELECT id,'PREVIEW',1005 FROM agents WHERE handle='chat-fixture'"
            ).is_err());
        }
        assert_eq!(&diesel::sql_query(retired).get_result::<OwnedObject>(connection)?, pending);
        assert_eq!(diesel::sql_query(live).load::<OwnedObject>(connection)?.as_slice(), &originals[1..]);

        let same_key = concat!("INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at)
                        SELECT id,", $fresh, ",'PENDING',1005 FROM agents WHERE handle='chat-fixture'");
        assert!(connection.batch_execute(same_key).is_err());
        // Simulate acknowledgment of the pending object's physical deletion.
        connection.batch_execute("DELETE FROM chat_attachment_retirements WHERE namespace='PENDING'")?;
        assert!(connection.batch_execute("DELETE FROM chat_attachment_used_keys").is_err());
        assert!(connection.batch_execute("UPDATE chat_attachment_used_keys SET object_id=object_id").is_err());
        assert!(connection.batch_execute(same_key).is_err());

        connection.batch_execute("DELETE FROM agents WHERE handle='chat-fixture'")?;
        let remaining = diesel::sql_query(retired).load::<OwnedObject>(connection)?;
        assert_eq!(remaining.as_slice(), &originals[1..]);
        assert!(connection.revert_last_migration($migrations).is_err());
        connection.batch_execute("DELETE FROM chat_attachment_retirements")?;
        assert!(connection.revert_last_migration($migrations).is_err());
    }};
}

#[test]
fn sqlite_attachment_migration_preserves_exact_retirement() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("attachment.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let runtime = tokio::runtime::Runtime::new()?;
    let store = runtime.block_on(Store::connect_sqlite(path.clone(), cipher))?;
    runtime.block_on(fixture(&store))?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    connection.batch_execute("PRAGMA foreign_keys=ON")?;
    assert_ownership!(
        &mut connection,
        SQLITE_MIGRATIONS,
        "hex(object_id)",
        "zeroblob(32)",
        "X'01900000000070008000000000000042'",
        "X'01900000000070008000000000000043'",
        true
    );
    Ok(())
}

#[test]
fn postgres_attachment_migration_preserves_exact_retirement() -> Result<(), TestError> {
    let _fixture_lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let schema = format!("attachment_migration_{}", std::process::id());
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
        let runtime = tokio::runtime::Runtime::new()?;
        let store = runtime.block_on(Store::connect_postgres(url.clone(), cipher))?;
        runtime.block_on(fixture(&store))?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        assert_ownership!(
            &mut connection,
            POSTGRES_MIGRATIONS,
            "CAST(object_id AS TEXT)",
            "decode(repeat('00',32),'hex')",
            "'01900000000070008000000000000042'::uuid",
            "'01900000000070008000000000000043'::uuid",
            false
        );
        Ok(())
    })();
    let cleanup = control.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"));
    support::combine(result, cleanup.map_err(Into::into)).map(|_| ())
}
