use super::{CANDIDATES, CHARGE};
use diesel::{
    Connection, RunQueryDsl, SqliteConnection, connection::SimpleConnection, sql_query,
    sql_types::Integer,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Keep identifiers numeric so each race changes just one fact.
fn fixture() -> Result<SqliteConnection> {
    let mut db = SqliteConnection::establish(":memory:")?;
    db.batch_execute("
        CREATE TABLE standalone_installations(user_id,computer_id);
        INSERT INTO standalone_installations VALUES(1,2);
        CREATE TABLE agents(id,computer_id,owner_user_id);
        INSERT INTO agents VALUES(3,2,1);
        CREATE TABLE standalone_agent_workspaces(agent_id,state);
        INSERT INTO standalone_agent_workspaces VALUES(3,'READY');
        CREATE TABLE agent_conversations(agent_id,conversation_id);
        INSERT INTO agent_conversations VALUES(3,4);
        CREATE TABLE conversations(id,source_state,source_snapshot,native_session_id);
        INSERT INTO conversations VALUES(4,'READY',5,6);
        CREATE TABLE conversation_native_state(conversation_id,execution_id,source_snapshot,native_session_id,ordinal,foreground,work_id);
        INSERT INTO conversation_native_state VALUES(4,7,5,6,10,'RUNNING',8);
        CREATE TABLE conversation_native_details(conversation_id,authentication_id);
        INSERT INTO conversation_native_details VALUES(4,9);
        CREATE TABLE conversation_work_items(conversation_id,reply_ready,goal_key);
        INSERT INTO conversation_work_items VALUES(4,1,11);
        CREATE TABLE conversation_goals(conversation_id,goal_key,disposition);
        INSERT INTO conversation_goals VALUES(4,11,'active');
        CREATE TABLE conversation_messages(conversation_id,receipt_order,role,received_at);
        INSERT INTO conversation_messages VALUES(4,12,'USER',100);
        CREATE TABLE conversation_continuation_counts(conversation_id PRIMARY KEY,admissions);
        CREATE TABLE conversation_stops(conversation_id,execution_id,work_id,stop_state);
        CREATE TABLE conversation_requests(conversation_id,execution_id,is_open);
        CREATE TABLE conversation_inputs(conversation_id,queue_state,deleted_at);
        CREATE TABLE agent_task_dispatches(conversation_id,execution_id,accepted_work,ended_at);
        CREATE TABLE conversation_launch_captures(operation_id,source_snapshot,retained_ordinal);
        INSERT INTO conversation_launch_captures VALUES(13,5,10);
    ")?;
    Ok(db)
}

fn candidates(db: &mut SqliteConnection) -> Result<i32> {
    #[derive(diesel::QueryableByName)]
    struct Count {
        #[diesel(sql_type = Integer)]
        total: i32,
    }
    Ok(
        sql_query(format!("SELECT COUNT(*) AS total FROM ({CANDIDATES})"))
            .bind::<Integer, _>(1)
            .bind::<Integer, _>(50)
            .bind::<Integer, _>(3)
            .get_result::<Count>(db)?
            .total,
    )
}

fn charge(db: &mut SqliteConnection) -> Result<usize> {
    let mut query = sql_query(CHARGE).into_boxed();
    for value in [13, 11, 4, 14, 5, 6, 12, 7, 8, 3] {
        query = query.bind::<Integer, _>(value);
    }
    Ok(query.execute(db)?)
}

const RESUME: &str = "UPDATE conversation_native_state SET execution_id=14,ordinal=11,foreground='IDLE',work_id=NULL";

#[test]
fn only_recent_interrupted_local_work_can_reopen() -> Result<()> {
    for change in [
        "UPDATE agents SET owner_user_id=2",
        "UPDATE conversation_native_state SET foreground='REQUIRES_ACTION'",
        "UPDATE conversation_messages SET received_at=1",
        "UPDATE conversation_work_items SET reply_ready=0",
        "UPDATE conversation_goals SET disposition='complete'",
        "INSERT INTO conversation_requests VALUES(4,7,1)",
        "INSERT INTO conversation_stops VALUES(4,7,8,'PENDING')",
        "INSERT INTO conversation_inputs VALUES(4,'PENDING',NULL)",
        "INSERT INTO agent_task_dispatches VALUES(4,7,8,NULL)",
        "INSERT INTO conversation_continuation_counts VALUES(4,3)",
    ] {
        let mut db = fixture()?;
        assert_eq!(candidates(&mut db)?, 1);
        db.batch_execute(change)?;
        assert_eq!(candidates(&mut db)?, 0, "{change}");
    }
    Ok(())
}

#[test]
fn fresh_idle_replaces_running_and_shares_the_continuation_limit() -> Result<()> {
    let mut db = fixture()?;
    assert_eq!(charge(&mut db)?, 0);
    db.batch_execute(RESUME)?;
    assert_eq!(candidates(&mut db)?, 0);
    db.batch_execute("INSERT INTO conversation_continuation_counts VALUES(4,2)")?;
    assert_eq!(charge(&mut db)?, 1);
    assert_eq!(charge(&mut db)?, 0);
    Ok(())
}

#[test]
fn recheck_stop_input_goal_and_launch_at_reservation() -> Result<()> {
    for change in [
        "UPDATE conversation_native_state SET ordinal=10",
        "UPDATE conversation_native_state SET native_session_id=99",
        "UPDATE conversation_native_state SET foreground='RUNNING'",
        "UPDATE conversation_goals SET disposition='paused'",
        "INSERT INTO conversation_messages VALUES(4,15,'USER',110)",
        "INSERT INTO conversation_stops VALUES(4,7,8,'ACCEPTED')",
        "INSERT INTO conversation_inputs VALUES(4,'PENDING',NULL)",
        "INSERT INTO conversation_requests VALUES(4,14,1)",
    ] {
        let mut db = fixture()?;
        db.batch_execute(RESUME)?;
        db.batch_execute(change)?;
        assert_eq!(charge(&mut db)?, 0, "{change}");
    }
    Ok(())
}

#[test]
fn concurrent_reservations_consume_only_the_matching_operation_once() -> Result<()> {
    use super::{EntityId, Interrupted, Offer, Restarts};
    use std::sync::atomic::AtomicBool;
    let agent = EntityId::generate(100)?;
    let operation = EntityId::generate(101)?;
    let previous = Interrupted {
        agent_id: agent,
        conversation_id: EntityId::generate(102)?,
        execution_id: EntityId::generate(103)?,
        authentication_id: EntityId::generate(104)?,
        source_snapshot: "source".into(),
        native_session_id: "session".into(),
        work_id: "work".into(),
        goal_key: "goal".into(),
        last_input: 1,
    };
    let restarts = Restarts(std::sync::OnceLock::from(std::collections::BTreeMap::from(
        [(
            agent,
            Offer {
                previous,
                operation,
                claimed: AtomicBool::new(true),
                used: AtomicBool::new(false),
            },
        )],
    )));
    assert!(restarts.take(agent, EntityId::generate(105)?).is_none());
    let wins = std::thread::scope(|scope| {
        let first = scope.spawn(|| restarts.take(agent, operation).is_some());
        let second = scope.spawn(|| restarts.take(agent, operation).is_some());
        [first, second]
            .into_iter()
            .map(|t| t.join())
            .filter(|r| matches!(r, Ok(true)))
            .count()
    });
    assert_eq!(wins, 1);
    Ok(())
}
