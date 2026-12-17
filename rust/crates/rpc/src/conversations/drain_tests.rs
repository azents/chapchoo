use super::*;
use std::{future::ready, task::Poll};

#[tokio::test]
async fn cancelled_conversation_drain_keeps_completed_stop_failure() {
    let drain = ConversationDrain::default();
    std::future::poll_fn(|context| {
        let cause = std::io::Error::other("Fixture Stop failure");
        let failure = chapchoo_service::ServiceError::infrastructure(cause);
        let mut finish = std::pin::pin!(drain.finish(
            std::future::pending(),
            ready(Err(failure)),
            ready(Ok(())),
        ));
        assert!(finish.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;
    let result = drain
        .finish(ready(Ok(())), ready(Ok(())), ready(Ok(())))
        .await;
    assert!(result.is_err_and(|e| {
        e.report()
            .is_some_and(|r| r.source_error().to_string() == "Fixture Stop failure")
    }));
}
