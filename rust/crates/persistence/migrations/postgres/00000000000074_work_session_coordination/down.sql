LOCK TABLE work_session_instructions, work_session_inbox IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM work_session_recoveries) OR EXISTS (SELECT 1 FROM work_session_inbox) OR EXISTS (SELECT 1 FROM work_session_instructions) OR EXISTS (SELECT 1 FROM work_sessions WHERE starts_stopped_at IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot downgrade while delegated work coordination evidence exists';
    END IF;
END;
$$;

DROP TABLE work_session_recoveries;
DROP TABLE work_session_inbox;
DROP TABLE work_session_instructions;
ALTER TABLE work_sessions DROP COLUMN starts_stopped_at;
ALTER TABLE work_sessions DROP COLUMN replaces_session_id;
ALTER TABLE work_session_assignments DROP COLUMN recovery_consumed;
