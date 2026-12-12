//! Run via scripts/check-change-loss.sh on an isolated broker.
use chapchoo_changes::{Change, Gap, Hub, Subscription};
use std::{env, time::Duration};
use tokio::{task::JoinSet, time::timeout};

async fn ready(hub: &Hub) -> Result<Subscription, Gap> {
    hub.ready().await?;
    hub.subscribe()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = env::args().nth(1).ok_or("missing port")?.parse::<u16>()?;
    let url = format!("redis://127.0.0.1:{port}/");
    timeout(Duration::from_secs(45), async {
        let mut tasks = JoinSet::new();
        let (a, first) = Hub::redis(&url, [1; 16])?;
        let (other, isolated) = Hub::redis(&url, [2; 16])?;
        assert!(a.subscribe().is_err());
        let started = std::time::Instant::now();
        tasks.spawn(first);
        tasks.spawn(isolated);
        let mut old = ready(&a).await?;
        assert!(started.elapsed() >= Duration::from_secs(3));
        let mut separate = ready(&other).await?;
        let (b, second) = Hub::redis(&url, [1; 16])?;
        let writer = tasks.spawn(second);
        assert_eq!(old.next().await, Err(Gap::Lost));
        let mut reader = ready(&a).await?;
        let mut peer = ready(&b).await?;
        b.publish(Change::Conversation("fixture".into()));
        assert_eq!(reader.next().await?, Change::Conversation("fixture".into()));
        assert_eq!(peer.next().await?, Change::Conversation("fixture".into()));
        other.publish(Change::Catalog);
        assert_eq!(separate.next().await?, Change::Catalog);
        b.admit_write()?;
        b.publish(Change::Reconcile);
        assert_eq!(reader.next().await, Err(Gap::Lost));
        let mut reader = ready(&a).await?;
        writer.abort();
        assert_eq!(reader.next().await, Err(Gap::Lost));
        assert_eq!(b.admit_write(), Err(Gap::Lost));
        let mut restored = ready(&a).await?;
        a.publish(Change::Access);
        assert_eq!(restored.next().await?, Change::Access);
        let client = redis::Client::open(url.as_str()).map_err(|_| Gap::Lost)?;
        let mut connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|_| Gap::Lost)?;
        redis::cmd("SET")
            .arg("restart-fixture")
            .arg("1")
            .query_async::<()>(&mut connection)
            .await
            .map_err(|_| Gap::Lost)?;
        assert_eq!(restored.next().await, Err(Gap::Lost));
        assert_eq!(separate.next().await, Err(Gap::Lost));
        let mut fresh = ready(&a).await?;
        let mut connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|_| Gap::Lost)?;
        let keys = redis::cmd("DBSIZE")
            .query_async::<u64>(&mut connection)
            .await
            .map_err(|_| Gap::Lost)?;
        assert_eq!(keys, 0);
        a.publish(Change::Catalog);
        assert_eq!(fresh.next().await?, Change::Catalog);
        tasks.shutdown().await;
        Ok::<_, Gap>(())
    })
    .await?
    .map_err(|gap| format!("unexpected delivery failure {gap:?}"))?;
    Ok(())
}
