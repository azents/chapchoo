//! The real SDK talks only to a scripted, loopback-only provider.
use super::*;
use aws_sdk_s3::{
    Client,
    config::{BehaviorVersion, Builder, Credentials, Region, retry::RetryConfig},
};
use std::io;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::{oneshot, watch},
    task::JoinHandle,
    time::timeout,
};

pub(super) const BYTES: [u8; 6] = [0, 1, 255, 3, 4, 5];
const VERSION: &str = "fixture-retry-version";
const BUDGET: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub(super) enum ReadReply {
    Exact,
    Denied,
    Missing,
    WrongVersion,
    WrongBytes,
}

pub(super) struct Fixture {
    pub storage: chapchoo_service::S3ChatUploads,
    reply: watch::Sender<ReadReply>,
    reads: Arc<AtomicUsize>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}

impl Fixture {
    pub(super) async fn start(store: Store, null_version: bool) -> Result<Self, TestError> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let sdk = Client::from_conf(
            Builder::new()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(Credentials::new("fixture", "fixture", None, None, "test"))
                .endpoint_url(format!("http://{}", listener.local_addr()?))
                .force_path_style(true)
                .retry_config(RetryConfig::disabled())
                .build(),
        );
        let storage = chapchoo_service::S3ChatUploads::new(
            store,
            sdk,
            "retry-fixture".into(),
            "private".into(),
            NonZeroUsize::MIN,
            NonZeroU64::new(1024).ok_or("Missing fixture ceiling")?,
            BUDGET,
        )?;
        let reads = Arc::new(AtomicUsize::new(0));
        let (reply, replies) = watch::channel(ReadReply::Exact);
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(serve(
            listener,
            replies,
            reads.clone(),
            stopped,
            null_version,
        ));
        Ok(Self {
            storage,
            reply,
            reads,
            stop,
            task,
        })
    }

    pub(super) fn reply_with(&self, value: ReadReply) {
        self.reply.send_replace(value);
    }

    pub(super) fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    pub(super) async fn finish(self) -> Result<(), TestError> {
        let _ = self.stop.send(());
        timeout(BUDGET, self.task).await???;
        Ok(())
    }
}

async fn serve(
    listener: TcpListener,
    replies: watch::Receiver<ReadReply>,
    reads: Arc<AtomicUsize>,
    mut stopped: oneshot::Receiver<()>,
    null_version: bool,
) -> io::Result<()> {
    let version = (!null_version).then_some(VERSION);
    let mut uploaded = None;
    loop {
        let (socket, _) = tokio::select! {
            accepted = listener.accept() => accepted?,
            _ = &mut stopped => return Ok(()),
        };
        let mut stream = BufReader::new(socket);
        let mut line = String::new();
        timeout(BUDGET, stream.read_line(&mut line)).await??;
        let mut fields = line.split_ascii_whitespace();
        let method = fields.next();
        let target = fields
            .next()
            .ok_or_else(|| io::Error::other("Missing request target"))?;
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if !path.starts_with("/retry-fixture/private/pending/") {
            return Err(io::Error::other(
                "Request escaped the fixture pending namespace",
            ));
        }
        let reply = *replies.borrow();
        let requested = if null_version && reads.load(Ordering::SeqCst) > 0 {
            Some("null")
        } else {
            version
        };
        let (status, response_version, body): (&str, Option<&str>, &[u8]) = match method {
            Some("PUT") if uploaded.is_none() => {
                uploaded = Some(path.to_owned());
                ("200 OK", version, &[])
            }
            Some("GET")
                if uploaded.as_deref() == Some(path)
                    && url::form_urlencoded::parse(query.as_bytes())
                        .filter_map(|(key, value)| (key == "versionId").then_some(value))
                        .eq(requested) =>
            {
                reads.fetch_add(1, Ordering::SeqCst);
                match reply {
                    ReadReply::Exact => ("200 OK", version, &BYTES),
                    ReadReply::Denied => (
                        "403 Forbidden",
                        None,
                        b"<Error><Code>AccessDenied</Code></Error>",
                    ),
                    ReadReply::Missing => (
                        "404 Not Found",
                        None,
                        b"<Error><Code>NoSuchVersion</Code></Error>",
                    ),
                    ReadReply::WrongVersion => ("200 OK", Some("fixture-other-version"), &BYTES),
                    ReadReply::WrongBytes => ("200 OK", Some(VERSION), &[0, 1, 254, 3, 4, 5]),
                }
            }
            _ => return Err(io::Error::other("Unexpected method, key or version")),
        };
        let version =
            response_version.map_or_else(String::new, |id| format!("x-amz-version-id: {id}\r\n"));
        let header = format!(
            "HTTP/1.1 {status}\r\n{version}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        // Drain request headers before replying so normal close won't reset the response.
        loop {
            line.clear();
            if timeout(BUDGET, stream.read_line(&mut line)).await?? == 0 || line == "\r\n" {
                break;
            }
        }
        stream.get_mut().write_all(header.as_bytes()).await?;
        stream.get_mut().write_all(body).await?;
        stream.get_mut().shutdown().await?;
    }
}
