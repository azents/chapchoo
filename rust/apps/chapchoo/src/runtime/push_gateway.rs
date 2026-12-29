use crate::AppError;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    routing::post,
};
use chapchoo_crypto::{BearerSecret, ExternalSecret, SecretDigest};
use chapchoo_persistence::{PushForwarderDestination, PushForwarderUse, Store};
use chapchoo_service::{
    AcceptanceTime, ApplePushOutcome, ApplePushProvider, ForwarderBinding, ForwarderDelivery,
    ForwarderEnrollment, ForwarderExpiry, ForwarderReceipt, PushProvider,
};
use std::{future::IntoFuture as _, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub(super) struct Gateway {
    pub listen: SocketAddr,
    pub publisher: Arc<ApplePushProvider>,
    pub sender: String,
    pub credential: SecretDigest,
}

struct Authority {
    store: Store,
    enabled_override: Option<bool>,
    publisher: Arc<ApplePushProvider>,
    sender: String,
    credential: SecretDigest,
    enrollments: Mutex<RateWindow>,
    deliveries: Mutex<RateWindow>,
}

#[derive(Default)]
struct RateWindow {
    minute: i64,
    count: u32,
}

impl RateWindow {
    fn allow(&mut self, now: i64, limit: u32) -> bool {
        let minute = now / 60_000;
        if self.minute != minute {
            self.minute = minute;
            self.count = 0;
        }
        if self.count >= limit {
            return false;
        }
        self.count += 1;
        true
    }
}

impl Gateway {
    pub async fn supervise(
        self,
        store: Store,
        enabled_override: Option<bool>,
        stop: CancellationToken,
    ) -> Result<(), AppError> {
        while !stop.is_cancelled() {
            if self
                .clone()
                .run(store.clone(), enabled_override, stop.clone())
                .await
                .is_err()
            {
                tracing::warn!("Push gateway unavailable");
            }
            tokio::select! {
                _ = stop.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
        Ok(())
    }

    async fn run(
        self,
        store: Store,
        enabled_override: Option<bool>,
        stop: CancellationToken,
    ) -> Result<(), AppError> {
        let listener = TcpListener::bind(self.listen).await?;
        let routes = Router::new()
            .route("/v1/push/enroll", post(enroll))
            .route("/v1/push/bind", post(bind))
            .route("/v1/push/deliver", post(deliver))
            .route("/v1/push/revoke", post(revoke))
            .layer(DefaultBodyLimit::max(6144))
            .with_state(Arc::new(Authority {
                store: store.clone(),
                enabled_override,
                publisher: self.publisher,
                sender: self.sender,
                credential: self.credential,
                enrollments: Mutex::default(),
                deliveries: Mutex::default(),
            }));
        let server =
            axum::serve(listener, routes).with_graceful_shutdown(stop.clone().cancelled_owned());
        let server = server.into_future();
        tokio::pin!(server);
        let mut prune = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                outcome = &mut server => {
                    outcome?;
                    return Ok(());
                }
                _ = prune.tick() => {
                    if store.prune_forwarder_grants().await.is_err() {
                        tracing::warn!("Could not prune expired push grants");
                    }
                }
            }
        }
    }
}

impl Authority {
    async fn enabled(&self) -> Result<(), StatusCode> {
        if self
            .store
            .push_enabled(self.enabled_override)
            .await
            .map_err(unavailable)?
        {
            Ok(())
        } else {
            Err(StatusCode::FORBIDDEN)
        }
    }
    fn admit(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        let bearer = headers
            .get(AUTHORIZATION)
            .and_then(|header| header.to_str().ok())
            .and_then(|header| header.strip_prefix("Bearer "))
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let bearer = parse(bearer)?;
        if !self.credential.matches(&bearer) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(())
    }
}

async fn enroll(
    State(authority): State<Arc<Authority>>,
    Json(request): Json<ForwarderEnrollment>,
) -> Result<Json<ForwarderReceipt>, StatusCode> {
    let publisher = authority.publisher.choice();
    if request.choice != authority.sender
        || request.topic != publisher.application_id
        || request.environment != publisher.environment
        || !identifier(&request.installation, 96)
        || request.recipient.len() != 43
        || !identifier(&request.recipient, 43)
        || !(32..=512).contains(&request.token.len())
        || !request.token.len().is_multiple_of(2)
        || !request.token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !authority
        .enrollments
        .lock()
        .await
        .allow(current_time()?, 60)
    {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    authority.enabled().await?;
    let grant = BearerSecret::generate().map_err(unavailable)?;
    let token = ExternalSecret::new(request.token.to_ascii_lowercase().into_bytes())
        .map_err(unavailable)?;
    authority
        .store
        .save_forwarder_grant(
            &PushForwarderDestination {
                grant: &grant,
                sender: &request.choice,
                installation: &request.installation,
                recipient: &request.recipient,
            },
            &token,
        )
        .await
        .map_err(unavailable)?;
    Ok(Json(ForwarderReceipt {
        grant: grant.expose().to_owned(),
    }))
}

async fn bind(
    State(authority): State<Arc<Authority>>,
    headers: HeaderMap,
    Json(request): Json<ForwarderBinding>,
) -> Result<Json<ForwarderExpiry>, StatusCode> {
    authority.admit(&headers)?;
    if request.choice != authority.sender {
        return Err(StatusCode::FORBIDDEN);
    }
    authority.enabled().await?;
    let grant = parse(&request.grant)?;
    let expiry = authority
        .store
        .bind_forwarder_grant(&PushForwarderDestination {
            grant: &grant,
            sender: &request.choice,
            installation: &request.installation,
            recipient: &request.recipient,
        })
        .await
        .map_err(unavailable)?
        .ok_or(StatusCode::GONE)?;
    Ok(Json(ForwarderExpiry { expires_at: expiry }))
}

async fn deliver(
    State(authority): State<Arc<Authority>>,
    headers: HeaderMap,
    Json(request): Json<ForwarderDelivery>,
) -> Result<StatusCode, StatusCode> {
    authority.admit(&headers)?;
    authority.enabled().await?;
    let now = current_time()?;
    if request.choice != authority.sender || !request.valid_at(now) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !authority.deliveries.lock().await.allow(now, 600) {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let grant = parse(&request.grant)?;
    let token = match authority
        .store
        .use_forwarder_grant(&authority.sender, &grant, request.recipient())
        .await
        .map_err(unavailable)?
    {
        PushForwarderUse::Invalid => return Err(StatusCode::GONE),
        PushForwarderUse::Throttled => return Err(StatusCode::TOO_MANY_REQUESTS),
        PushForwarderUse::Token(token) => token,
    };
    let token = std::str::from_utf8(token.expose()).map_err(unavailable)?;
    let result = tokio::time::timeout(
        Duration::from_millis(1500),
        request.publish(&authority.publisher, token),
    )
    .await;
    match result {
        Ok(ApplePushOutcome::Accepted) => Ok(StatusCode::NO_CONTENT),
        Ok(ApplePushOutcome::InvalidDestination) => {
            authority
                .store
                .revoke_forwarder_grant(&authority.sender, &grant)
                .await
                .map_err(unavailable)?;
            Err(StatusCode::GONE)
        }
        Ok(ApplePushOutcome::Retryable) => Err(StatusCode::SERVICE_UNAVAILABLE),
        Ok(ApplePushOutcome::Rejected) | Err(_) => Err(StatusCode::BAD_GATEWAY),
    }
}

async fn revoke(
    State(authority): State<Arc<Authority>>,
    headers: HeaderMap,
    Json(request): Json<ForwarderReceipt>,
) -> Result<StatusCode, StatusCode> {
    authority.admit(&headers)?;
    let grant = parse(&request.grant)?;
    authority
        .store
        .revoke_forwarder_grant(&authority.sender, &grant)
        .await
        .map_err(unavailable)?;
    Ok(StatusCode::NO_CONTENT)
}

fn parse(value: &str) -> Result<BearerSecret, StatusCode> {
    BearerSecret::parse(value.to_owned()).map_err(|_| StatusCode::BAD_REQUEST)
}

fn identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn unavailable(_error: impl std::fmt::Debug) -> StatusCode {
    StatusCode::SERVICE_UNAVAILABLE
}

fn current_time() -> Result<i64, StatusCode> {
    AcceptanceTime::System.now().map_err(unavailable)
}
