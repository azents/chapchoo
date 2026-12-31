-- Rebuild the receipt graph while foreign key checks remain enabled.

-- Copy parents before children and drop the old graph in reverse order.

CREATE TEMP TABLE chat_receipt_rebuild_guard (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO chat_receipt_rebuild_guard
SELECT (SELECT foreign_keys FROM pragma_foreign_keys)=1
   AND (SELECT legacy_alter_table FROM pragma_legacy_alter_table)=0
   AND NOT EXISTS (
       SELECT 1 FROM sqlite_schema s JOIN pragma_foreign_key_list(s.name) fk
       WHERE s.type='table' AND fk.[table] IN ('conversation_messages', 'agent_task_runs', 'chat_attachment_input_receipts', 'chat_attachments', 'notification_deliveries', 'agent_task_dispatch_runs', 'chat_agent_attachment_stages', 'chat_attachment_objects', 'chat_attachment_originals')
         AND s.name NOT IN ('conversation_messages', 'agent_task_runs', 'chat_attachment_input_receipts', 'chat_attachments', 'notification_deliveries', 'agent_task_dispatch_runs', 'chat_agent_attachment_stages', 'chat_attachment_objects', 'chat_attachment_originals','conversation_input_results')
   )
   AND NOT EXISTS (
       SELECT 1 FROM sqlite_schema s
       WHERE s.type='index' AND s.sql IS NOT NULL AND s.tbl_name IN ('conversation_messages', 'agent_task_runs', 'chat_attachment_input_receipts', 'chat_attachments', 'notification_deliveries', 'agent_task_dispatch_runs', 'chat_agent_attachment_stages', 'chat_attachment_objects', 'chat_attachment_originals')
         AND s.name NOT IN ('attachment_message_scope', 'chat_attachments_conversation', 'chat_attachment_s3_pregrant_expiry', 'chat_attachment_source_request', 'chat_attachment_original_parent', 'chat_attachment_pending_finalize_expiry', 'chat_agent_attachment_stage_owner', 'agent_task_runs_busy_schedule', 'agent_task_runs_pending_reminders', 'agent_task_runs_task_activity', 'agent_task_runs_pending_reports', 'agent_task_runs_pending_dispatch', 'agent_task_dispatch_runs_current', 'incoming_messages_by_conversation', 'delivered_generation_message', 'delivered_generation_request', 'notification_deliveries_by_due', 'notification_deliveries_by_expiry', 'notification_deliveries_by_conversation', 'conversation_messages_by_source_input')
   )
   AND NOT EXISTS (
       SELECT 1 FROM sqlite_schema s
       WHERE s.type='trigger' AND s.tbl_name IN ('conversation_messages', 'agent_task_runs', 'chat_attachment_input_receipts', 'chat_attachments', 'notification_deliveries', 'agent_task_dispatch_runs', 'chat_agent_attachment_stages', 'chat_attachment_objects', 'chat_attachment_originals')
         AND s.name NOT IN ('refuse_chat_attachment_replacement', 'keep_chat_attachment_scope', 'check_new_chat_attachment_key', 'reserve_chat_attachment_key', 'keep_chat_attachment_key', 'retire_chat_attachment_object', 'require_chat_attachment_original_scope', 'keep_chat_attachment_original')
   );

DROP VIEW conversation_chat_history;

CREATE TABLE receipt_rebuild_conversation_messages (
    id BLOB PRIMARY KEY NOT NULL CHECK(length(id)=16),
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK(role IN ('USER','AGENT')),
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB))>0),
    receipt_order BIGINT NOT NULL CHECK(receipt_order>0),
    received_at BIGINT NOT NULL CHECK(received_at>=0),
    source_input_id BLOB,
    source_input_request_id TEXT,
    original_accepted_at BIGINT,
    UNIQUE(conversation_id,receipt_order),
    CHECK((role='USER' AND source_input_id IS NOT NULL AND length(source_input_id)=16 AND source_input_request_id IS NOT NULL AND length(source_input_request_id) BETWEEN 1 AND 128 AND original_accepted_at IS NOT NULL)
       OR (role='AGENT' AND source_input_id IS NULL AND source_input_request_id IS NULL AND original_accepted_at IS NULL))
);

CREATE UNIQUE INDEX receipt_rebuild_attachment_message_scope ON receipt_rebuild_conversation_messages(conversation_id,id);

CREATE TABLE "receipt_rebuild_agent_task_runs" (
    id BLOB PRIMARY KEY NOT NULL CHECK((typeof(id)='blob' AND length(id)=16)),
    task_id BLOB NOT NULL REFERENCES agent_tasks(id) ON DELETE CASCADE CHECK((typeof(task_id)='blob' AND length(task_id)=16)),
    schedule_id BLOB CHECK(schedule_id IS NULL OR (typeof(schedule_id)='blob' AND length(schedule_id)=16)),
    due_at BIGINT NOT NULL,
    admitted_at BIGINT NOT NULL CHECK(admitted_at >= due_at),
    schedule_definition TEXT,
    fixed_reminder BOOLEAN NOT NULL CHECK(fixed_reminder IN (TRUE,FALSE)),
    server_publishable BOOLEAN NOT NULL CHECK(server_publishable IN (TRUE,FALSE) AND (server_publishable=FALSE OR fixed_reminder=TRUE)),
    finished_at BIGINT CHECK(finished_at >= admitted_at),
    result TEXT CHECK(result IN ('SUCCEEDED','FAILED','CANCELLED','SKIPPED')),
    result_evidence TEXT,
    chat_message_id BLOB REFERENCES receipt_rebuild_conversation_messages(id) ON DELETE SET NULL CHECK(chat_message_id IS NULL OR (typeof(chat_message_id)='blob' AND length(chat_message_id)=16)),
    cause_kind TEXT NOT NULL DEFAULT 'SCHEDULE' CHECK(cause_kind IN ('SCHEDULE','MANUAL','REVIEW','EVENT')),
    cause_key TEXT CHECK(length(cause_key) BETWEEN 1 AND 128),
    continuation_count INTEGER NOT NULL DEFAULT 0 CHECK(continuation_count BETWEEN 0 AND 3),
    follow_up_pending BOOLEAN NOT NULL DEFAULT FALSE CHECK(follow_up_pending IN (TRUE,FALSE)),
    stop_request_id TEXT,
    stop_notice_at BIGINT,
    connection_wait_started_at BIGINT,
    connection_wait_ms BIGINT NOT NULL DEFAULT 0 CHECK(connection_wait_ms >= 0),
    result_fingerprint BLOB CHECK(length(result_fingerprint)=32),
    report_body TEXT,
    silence_reason TEXT,
    document_preserved BOOLEAN NOT NULL DEFAULT FALSE CHECK(document_preserved IN (TRUE,FALSE)),
    report_priority TEXT CHECK(report_priority IN ('PROMPT','ROUTINE')),
    CHECK((cause_kind='SCHEDULE' AND schedule_id IS NOT NULL AND schedule_definition IS NOT NULL AND cause_key IS NULL)
       OR (cause_kind<>'SCHEDULE' AND schedule_id IS NULL AND schedule_definition IS NULL AND cause_key IS NOT NULL AND fixed_reminder=FALSE)),
    CHECK((report_body IS NULL) = (report_priority IS NULL)),
    FOREIGN KEY(task_id,schedule_id) REFERENCES agent_task_schedules(task_id,id) ON DELETE CASCADE,
    UNIQUE(schedule_id,due_at),
    UNIQUE(task_id,cause_kind,cause_key),
    CHECK((finished_at IS NULL AND result IS NULL AND result_evidence IS NULL)
       OR (finished_at IS NOT NULL AND result IS NOT NULL AND result_evidence IS NOT NULL))
);

CREATE TABLE receipt_rebuild_chat_attachment_input_receipts (
    message_id BLOB PRIMARY KEY NOT NULL REFERENCES receipt_rebuild_conversation_messages(id) ON DELETE CASCADE,
    target_snapshot TEXT CHECK(target_snapshot IS NULL OR (typeof(target_snapshot)='text' AND length(target_snapshot) BETWEEN 1 AND 512)),
    pickup_key TEXT CHECK(pickup_key IS NULL OR (typeof(pickup_key)='text' AND length(CAST(pickup_key AS BLOB)) BETWEEN 1 AND 4096)),
    native_message_id TEXT CHECK(native_message_id IS NULL OR (pickup_key IS NOT NULL AND typeof(native_message_id)='text' AND length(CAST(native_message_id AS BLOB)) BETWEEN 1 AND 512)),
    retry_of_input BLOB CHECK(retry_of_input IS NULL OR (typeof(retry_of_input)='blob' AND length(retry_of_input)=16)),
    retry_of_request TEXT CHECK(retry_of_request IS NULL OR (typeof(retry_of_request)='text' AND length(CAST(retry_of_request AS BLOB)) BETWEEN 1 AND 128)),
    CHECK((retry_of_input IS NULL)=(retry_of_request IS NULL))
) WITHOUT ROWID;

CREATE TABLE receipt_rebuild_chat_attachments (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    uploader_user_id BLOB CHECK(uploader_user_id IS NULL OR (typeof(uploader_user_id)='blob' AND length(uploader_user_id)=16)),
    input_id BLOB,
    message_id BLOB,
    ordinal BIGINT CHECK(typeof(ordinal)='integer' AND ordinal>=0 OR ordinal IS NULL),
    display_name TEXT NOT NULL CHECK(typeof(display_name)='text' AND length(display_name)>0),
    FOREIGN KEY(conversation_id,input_id) REFERENCES conversation_inputs(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,message_id) REFERENCES receipt_rebuild_conversation_messages(conversation_id,id) ON DELETE CASCADE,
    CHECK((input_id IS NULL AND message_id IS NULL AND ordinal IS NULL)
        OR (input_id IS NOT NULL AND message_id IS NULL AND ordinal IS NOT NULL AND uploader_user_id IS NOT NULL)
        OR (input_id IS NULL AND message_id IS NOT NULL AND ordinal IS NOT NULL)),
    UNIQUE(input_id,ordinal),
    UNIQUE(message_id,ordinal)
) WITHOUT ROWID;

CREATE UNIQUE INDEX receipt_rebuild_chat_attachment_original_parent ON receipt_rebuild_chat_attachments(id,message_id);

CREATE TABLE receipt_rebuild_notification_deliveries (
    id INTEGER PRIMARY KEY,
    registration_id BLOB NOT NULL,
    generation BIGINT NOT NULL,
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    message_id BLOB,
    request_occurrence_id TEXT,
    due_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL CHECK(expires_at > due_at),
    claim_id BLOB,
    lease_until BIGINT,
    handing_off BOOLEAN NOT NULL DEFAULT FALSE,
    CHECK((message_id IS NULL) <> (request_occurrence_id IS NULL)),
    CHECK((claim_id IS NULL) = (lease_until IS NULL)),
    CHECK(NOT handing_off OR claim_id IS NOT NULL),
    FOREIGN KEY(registration_id,generation)
        REFERENCES notification_registrations(id,generation) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,message_id)
        REFERENCES receipt_rebuild_conversation_messages(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,request_occurrence_id)
        REFERENCES conversation_requests(conversation_id,occurrence_id) ON DELETE CASCADE
);

CREATE TABLE receipt_rebuild_agent_task_dispatch_runs (
    dispatch_id BLOB NOT NULL REFERENCES agent_task_dispatches(id) ON DELETE CASCADE,
    run_id BLOB NOT NULL REFERENCES receipt_rebuild_agent_task_runs(id) ON DELETE CASCADE,
    task_revision BIGINT NOT NULL CHECK(task_revision > 0),
    current BOOLEAN NOT NULL DEFAULT TRUE CHECK(current IN (TRUE,FALSE)),
    PRIMARY KEY(dispatch_id,run_id)
);

CREATE TABLE receipt_rebuild_chat_agent_attachment_stages (
    attachment_id BLOB PRIMARY KEY NOT NULL REFERENCES receipt_rebuild_chat_attachments(id) ON DELETE CASCADE,
    batch_id BLOB NOT NULL CHECK(typeof(batch_id)='blob' AND length(batch_id)=16),
    ordinal INTEGER NOT NULL CHECK(typeof(ordinal)='integer' AND ordinal>=0),
    needs_preview INTEGER NOT NULL CHECK(needs_preview IN (0,1)), owner_control_id BLOB REFERENCES control_instances(id),
    UNIQUE(batch_id,ordinal)
) WITHOUT ROWID;

CREATE TABLE receipt_rebuild_chat_attachment_objects (
    object_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(object_id)='blob' AND length(object_id)=16),
    attachment_id BLOB NOT NULL REFERENCES receipt_rebuild_chat_attachments(id) ON DELETE CASCADE,
    namespace TEXT NOT NULL CHECK(namespace IN ('PENDING','PREVIEW')),
    write_started_at BIGINT NOT NULL CHECK(typeof(write_started_at)='integer'),
    write_context TEXT,
    completed_at BIGINT CHECK(typeof(completed_at)='integer' AND completed_at>=write_started_at OR completed_at IS NULL),
    size_bytes BIGINT CHECK(typeof(size_bytes)='integer' AND size_bytes>=0 OR size_bytes IS NULL),
    sha256 BLOB CHECK(typeof(sha256)='blob' AND length(sha256)=32 OR sha256 IS NULL), s3_issue_before INTEGER
    CHECK(s3_issue_before IS NULL OR (typeof(s3_issue_before)='integer' AND completed_at IS NULL AND write_context IS NOT NULL AND write_context='"Reserved"' AND s3_issue_before>write_started_at)), s3_finalize_before INTEGER
    CHECK(s3_finalize_before IS NULL OR (typeof(s3_finalize_before)='integer' AND write_context IS NOT NULL AND s3_finalize_before>write_started_at)),
    CHECK((completed_at IS NULL AND size_bytes IS NULL AND sha256 IS NULL)
        OR (completed_at IS NOT NULL AND size_bytes IS NOT NULL AND sha256 IS NOT NULL)),
    UNIQUE(attachment_id,namespace)
) WITHOUT ROWID;

CREATE TABLE receipt_rebuild_chat_attachment_originals (
    attachment_id BLOB PRIMARY KEY NOT NULL,
    message_id BLOB NOT NULL,
    computer_id BLOB NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16),
    original_path TEXT NOT NULL,
    identity_kind TEXT NOT NULL CHECK(typeof(identity_kind)='text' AND length(CAST(identity_kind AS BLOB)) BETWEEN 1 AND 64 AND instr(identity_kind,char(0))=0),
    volume_identity BLOB NOT NULL CHECK(typeof(volume_identity)='blob' AND length(volume_identity) BETWEEN 1 AND 1024),
    file_identity BLOB NOT NULL CHECK(typeof(file_identity)='blob' AND length(file_identity) BETWEEN 1 AND 1024),
    CHECK(typeof(original_path)='text' AND ((identity_kind='macos-token-v2' AND original_path='' AND length(volume_identity)=16 AND length(file_identity)=16) OR (identity_kind<>'macos-token-v2' AND substr(original_path,1,1)='/' AND length(CAST(original_path AS BLOB)) BETWEEN 2 AND 4096 AND instr(original_path,char(0))=0))),
    FOREIGN KEY(attachment_id,message_id) REFERENCES receipt_rebuild_chat_attachments(id,message_id) ON DELETE CASCADE
) WITHOUT ROWID;

INSERT INTO receipt_rebuild_conversation_messages(id, conversation_id, role, body, receipt_order, received_at, source_input_id, source_input_request_id, original_accepted_at)
SELECT id, conversation_id, role, body, receipt_order, received_at, source_input_id, source_input_request_id, original_accepted_at FROM conversation_messages;

INSERT INTO receipt_rebuild_agent_task_runs(id, task_id, schedule_id, due_at, admitted_at, schedule_definition, fixed_reminder, server_publishable, finished_at, result, result_evidence, chat_message_id, cause_kind, cause_key, continuation_count, follow_up_pending, stop_request_id, stop_notice_at, connection_wait_started_at, connection_wait_ms, result_fingerprint, report_body, silence_reason, document_preserved, report_priority)
SELECT id, task_id, schedule_id, due_at, admitted_at, schedule_definition, fixed_reminder, server_publishable, finished_at, result, result_evidence, chat_message_id, cause_kind, cause_key, continuation_count, follow_up_pending, stop_request_id, stop_notice_at, connection_wait_started_at, connection_wait_ms, result_fingerprint, report_body, silence_reason, document_preserved, report_priority FROM agent_task_runs;

INSERT INTO receipt_rebuild_chat_attachment_input_receipts(message_id, target_snapshot, pickup_key, native_message_id, retry_of_input, retry_of_request)
SELECT message_id, target_snapshot, pickup_key, native_message_id, retry_of_input, retry_of_request FROM chat_attachment_input_receipts;

INSERT INTO receipt_rebuild_chat_attachments(id, conversation_id, uploader_user_id, input_id, message_id, ordinal, display_name)
SELECT id, conversation_id, uploader_user_id, input_id, message_id, ordinal, display_name FROM chat_attachments;

INSERT INTO receipt_rebuild_notification_deliveries(id, registration_id, generation, conversation_id, message_id, request_occurrence_id, due_at, expires_at, claim_id, lease_until, handing_off)
SELECT id, registration_id, generation, conversation_id, message_id, request_occurrence_id, due_at, expires_at, claim_id, lease_until, handing_off FROM notification_deliveries;

INSERT INTO receipt_rebuild_agent_task_dispatch_runs(dispatch_id, run_id, task_revision, current)
SELECT dispatch_id, run_id, task_revision, current FROM agent_task_dispatch_runs;

INSERT INTO receipt_rebuild_chat_agent_attachment_stages(attachment_id, batch_id, ordinal, needs_preview, owner_control_id)
SELECT attachment_id, batch_id, ordinal, needs_preview, owner_control_id FROM chat_agent_attachment_stages;

INSERT INTO receipt_rebuild_chat_attachment_objects(object_id, attachment_id, namespace, write_started_at, write_context, completed_at, size_bytes, sha256, s3_issue_before, s3_finalize_before)
SELECT object_id, attachment_id, namespace, write_started_at, write_context, completed_at, size_bytes, sha256, s3_issue_before, s3_finalize_before FROM chat_attachment_objects;

INSERT INTO receipt_rebuild_chat_attachment_originals(attachment_id, message_id, computer_id, original_path, identity_kind, volume_identity, file_identity)
SELECT attachment_id, message_id, computer_id, original_path, identity_kind, volume_identity, file_identity FROM chat_attachment_originals;

DROP TABLE chat_attachment_originals;

DROP TABLE chat_attachment_objects;

DROP TABLE chat_agent_attachment_stages;

DROP TABLE agent_task_dispatch_runs;

DROP TABLE notification_deliveries;

DROP TABLE chat_attachments;

DROP TABLE chat_attachment_input_receipts;

DROP TABLE agent_task_runs;

DROP TABLE conversation_messages;

ALTER TABLE receipt_rebuild_conversation_messages RENAME TO conversation_messages;

ALTER TABLE receipt_rebuild_agent_task_runs RENAME TO agent_task_runs;

ALTER TABLE receipt_rebuild_chat_attachment_input_receipts RENAME TO chat_attachment_input_receipts;

ALTER TABLE receipt_rebuild_chat_attachments RENAME TO chat_attachments;

ALTER TABLE receipt_rebuild_notification_deliveries RENAME TO notification_deliveries;

ALTER TABLE receipt_rebuild_agent_task_dispatch_runs RENAME TO agent_task_dispatch_runs;

ALTER TABLE receipt_rebuild_chat_agent_attachment_stages RENAME TO chat_agent_attachment_stages;

ALTER TABLE receipt_rebuild_chat_attachment_objects RENAME TO chat_attachment_objects;

ALTER TABLE receipt_rebuild_chat_attachment_originals RENAME TO chat_attachment_originals;

CREATE UNIQUE INDEX attachment_message_scope ON conversation_messages(conversation_id,id);

CREATE INDEX chat_attachments_conversation ON chat_attachments(conversation_id);

CREATE INDEX chat_attachment_s3_pregrant_expiry ON chat_attachment_objects(s3_issue_before,attachment_id)
WHERE s3_issue_before IS NOT NULL;

CREATE INDEX chat_attachment_source_request ON conversation_messages(conversation_id,source_input_request_id)
WHERE source_input_request_id IS NOT NULL;

CREATE UNIQUE INDEX chat_attachment_original_parent ON chat_attachments(id,message_id);

CREATE INDEX chat_attachment_pending_finalize_expiry ON chat_attachment_objects(s3_finalize_before,attachment_id)
    WHERE namespace='PENDING' AND completed_at IS NULL AND s3_finalize_before IS NOT NULL;

CREATE INDEX chat_agent_attachment_stage_owner ON chat_agent_attachment_stages(owner_control_id,batch_id)
    WHERE ordinal=0 AND owner_control_id IS NOT NULL;

CREATE UNIQUE INDEX agent_task_runs_busy_schedule ON agent_task_runs(schedule_id) WHERE finished_at IS NULL;

CREATE INDEX agent_task_runs_pending_reminders ON agent_task_runs(due_at) WHERE server_publishable=TRUE AND finished_at IS NULL;

CREATE INDEX agent_task_runs_task_activity ON agent_task_runs(task_id,admitted_at DESC,id DESC);

CREATE INDEX agent_task_runs_pending_reports ON agent_task_runs(finished_at,id)
WHERE report_body IS NOT NULL AND chat_message_id IS NULL;

CREATE INDEX agent_task_runs_pending_dispatch ON agent_task_runs(admitted_at,id)
WHERE server_publishable=FALSE AND finished_at IS NULL;

CREATE UNIQUE INDEX agent_task_dispatch_runs_current ON agent_task_dispatch_runs(run_id) WHERE current=TRUE;

CREATE INDEX incoming_messages_by_conversation
ON conversation_messages(conversation_id,receipt_order)
WHERE role='AGENT';

CREATE UNIQUE INDEX delivered_generation_message
ON notification_deliveries(registration_id,generation,message_id)
WHERE message_id IS NOT NULL;

CREATE UNIQUE INDEX delivered_generation_request
ON notification_deliveries(registration_id,generation,conversation_id,request_occurrence_id)
WHERE request_occurrence_id IS NOT NULL;

CREATE INDEX notification_deliveries_by_due
ON notification_deliveries(due_at,id) WHERE NOT handing_off;

CREATE INDEX notification_deliveries_by_expiry
ON notification_deliveries(expires_at,id);

CREATE INDEX notification_deliveries_by_conversation
ON notification_deliveries(conversation_id);

DROP INDEX receipt_rebuild_attachment_message_scope;

DROP INDEX receipt_rebuild_chat_attachment_original_parent;

CREATE TRIGGER refuse_chat_attachment_replacement BEFORE INSERT ON chat_attachments
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachments WHERE id=NEW.id)
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE input_id=NEW.input_id AND ordinal=NEW.ordinal)
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE message_id=NEW.message_id AND ordinal=NEW.ordinal)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment identity or slot already claimed');
END;

CREATE TRIGGER keep_chat_attachment_scope BEFORE UPDATE ON chat_attachments
FOR EACH ROW
WHEN NEW.id IS NOT OLD.id OR NEW.conversation_id IS NOT OLD.conversation_id OR NEW.uploader_user_id IS NOT OLD.uploader_user_id
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE input_id=NEW.input_id AND ordinal=NEW.ordinal AND id<>OLD.id)
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE message_id=NEW.message_id AND ordinal=NEW.ordinal AND id<>OLD.id)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment identity, scope or slot conflict');
END;

CREATE TRIGGER check_new_chat_attachment_key BEFORE INSERT ON chat_attachment_objects
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachment_used_keys WHERE object_id=NEW.object_id)
    OR EXISTS(SELECT 1 FROM chat_attachment_objects WHERE attachment_id=NEW.attachment_id AND namespace=NEW.namespace)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment object key or slot already claimed');
END;

CREATE TRIGGER reserve_chat_attachment_key AFTER INSERT ON chat_attachment_objects
FOR EACH ROW
BEGIN
    SELECT RAISE(ABORT,'Pending Chat attachment requires an uploader')
        WHERE NEW.namespace='PENDING' AND NOT EXISTS(
            SELECT 1 FROM chat_attachments WHERE id=NEW.attachment_id AND uploader_user_id IS NOT NULL
        );
    INSERT INTO chat_attachment_used_keys(object_id) VALUES(NEW.object_id);
END;

CREATE TRIGGER keep_chat_attachment_key BEFORE UPDATE ON chat_attachment_objects
FOR EACH ROW
WHEN NEW.object_id IS NOT OLD.object_id OR NEW.namespace IS NOT OLD.namespace OR NEW.attachment_id IS NOT OLD.attachment_id
BEGIN
    SELECT RAISE(ABORT,'Chat attachment object identity is immutable');
END;

CREATE TRIGGER retire_chat_attachment_object
BEFORE DELETE ON chat_attachment_objects
FOR EACH ROW
BEGIN
    INSERT INTO chat_attachment_retirements(object_id,namespace,write_started_at,write_context,completed_at)
    VALUES(OLD.object_id,OLD.namespace,OLD.write_started_at,OLD.write_context,OLD.completed_at);
END;

CREATE TRIGGER require_chat_attachment_original_scope BEFORE INSERT ON chat_attachment_originals
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachment_originals WHERE attachment_id=NEW.attachment_id)
    OR NOT EXISTS(
        SELECT 1 FROM chat_attachments f JOIN conversations c ON c.id=f.conversation_id
        JOIN agents a ON a.id=c.agent_id
        WHERE f.id=NEW.attachment_id AND f.message_id=NEW.message_id AND a.computer_id=NEW.computer_id
          AND ((a.computer_kind='LOCAL')=(NEW.identity_kind='macos-token-v2'))
    )
BEGIN
    SELECT RAISE(ABORT,'Chat original requires its exact receipt and Computer');
END;

CREATE TRIGGER keep_chat_attachment_original BEFORE UPDATE ON chat_attachment_originals
BEGIN
    SELECT RAISE(ABORT,'Chat original reference is immutable');
END;

CREATE VIEW conversation_chat_history AS
    SELECT id, conversation_id, role, body, receipt_order, received_at,
           source_input_id, source_input_request_id, original_accepted_at,
           CAST(NULL AS TEXT) AS caption_body
    FROM conversation_messages
    UNION ALL
    SELECT id, conversation_id, role, body, receipt_order, received_at,
           NULL, NULL, NULL, body
    FROM conversation_voice_captions;

CREATE INDEX conversation_messages_by_source_input ON conversation_messages(conversation_id,source_input_id);

CREATE TABLE conversation_input_results (
    conversation_id BLOB NOT NULL,
    source_snapshot TEXT NOT NULL CHECK(length(source_snapshot) BETWEEN 1 AND 512),
    native_session_id TEXT NOT NULL CHECK(length(native_session_id) BETWEEN 1 AND 512),
    event_kind TEXT NOT NULL CHECK(event_kind IN ('ITEM','JOURNAL')),
    event_id TEXT NOT NULL CHECK(length(event_id) BETWEEN 1 AND 512),
    operation_id BLOB NOT NULL CHECK(typeof(operation_id)='blob' AND length(operation_id)=16),
    message_id BLOB NOT NULL UNIQUE CHECK(typeof(message_id)='blob' AND length(message_id)=16),
    PRIMARY KEY(conversation_id,source_snapshot,native_session_id,event_kind,event_id),
    FOREIGN KEY(conversation_id,message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE
);
CREATE INDEX conversation_input_results_by_operation
ON conversation_input_results(conversation_id,operation_id);

CREATE TABLE conversation_input_text_grants (
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    operation_id BLOB NOT NULL CHECK(typeof(operation_id)='blob' AND length(operation_id)=16),
    publication_id BLOB NOT NULL UNIQUE CHECK(typeof(publication_id)='blob' AND length(publication_id)=16),
    execution_id BLOB NOT NULL CHECK(typeof(execution_id)='blob' AND length(execution_id)=16),
    source_snapshot TEXT NOT NULL CHECK(length(source_snapshot) BETWEEN 1 AND 512),
    native_session_id TEXT NOT NULL CHECK(length(native_session_id) BETWEEN 1 AND 512),
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    accepted_at BIGINT NOT NULL,
    reply_work_key TEXT,
    submitted_text TEXT,
    first_message_id BLOB,
    PRIMARY KEY(conversation_id,operation_id),
    FOREIGN KEY(conversation_id,first_message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE,
    CHECK((submitted_text IS NOT NULL AND first_message_id IS NULL)
       OR (submitted_text IS NULL AND first_message_id IS NOT NULL))
);

ALTER TABLE conversation_inputs ADD COLUMN reply_work_key TEXT;

INSERT INTO chat_receipt_rebuild_guard
SELECT NOT EXISTS (SELECT 1 FROM pragma_foreign_key_check);

DROP TABLE chat_receipt_rebuild_guard;
