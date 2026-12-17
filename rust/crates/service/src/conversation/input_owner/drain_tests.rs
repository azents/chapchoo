use super::*;
use std::{future::ready, task::Poll};

#[tokio::test]
async fn cancelled_input_drain_keeps_completed_worker_failure() {
    let drain = InputDrain::default();
    std::future::poll_fn(|context| {
        let first = ServiceError::infrastructure(std::io::Error::other("Fixture worker failure"));
        let mut finish =
            std::pin::pin!(drain.finish(ready(Ok(())), ready(Err(first)), std::future::pending(),));
        assert!(finish.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;
    let result = drain
        .finish(ready(Ok(())), ready(Ok(())), ready(Ok(())))
        .await;
    assert!(result.is_err_and(|e| {
        e.report()
            .is_some_and(|r| r.source_error().to_string() == "Fixture worker failure")
    }));
}
