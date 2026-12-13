//! Run only via scripts/check-change-loss.sh against an isolated broker.
use chapchoo_changes::{Continuity, Gap, Refresh};
use redis::{Client, Connection, PubSub, cmd};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

type Failure = Box<dyn std::error::Error>;
const BUS: &str = "fixture.changes";
const TTL: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(200);

fn connect(port: u16) -> Result<Connection, Failure> {
    let client = Client::open(format!("redis://127.0.0.1:{port}/"))?;
    let conn = client.get_connection_with_timeout(TTL)?;
    conn.set_read_timeout(Some(TTL))?;
    conn.set_write_timeout(Some(TTL))?;
    Ok(conn)
}

fn publish(conn: &mut Connection, epoch: u8, seq: u64) -> Result<(), Failure> {
    let watchers: usize = cmd("PUBLISH")
        .arg(BUS)
        .arg(format!("{epoch}:{seq}"))
        .query(conn)?;
    assert!(watchers > 0);
    Ok(())
}

fn writer(port: u16, path: &Path) -> Result<(), Failure> {
    let mut live = connect(port)?;
    let mut presence = live.as_pubsub();
    presence.subscribe("fixture.producers.1")?;
    let mut tx = connect(port)?;
    let (commands, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if commands.send(line).is_err() {
                break;
            }
        }
    });
    for seq in 0.. {
        publish(&mut tx, 1, seq)?;
        match rx.recv_timeout(TICK) {
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Ok(line) if line == "commit" => {
                // External state remains readable even after this process dies.
                fs::write(path, "committed")?;
                writeln!(io::stdout(), "stored")?;
            }
            _ => return Err("lost fixture owner".into()),
        }
    }
    Ok(())
}

fn check<T>(result: Result<T, Gap>) -> Result<T, Failure> {
    result.map_err(|gap| format!("unexpected gap {gap:?}").into())
}

fn subscribe(control: &mut Connection, sub: &mut PubSub<'_>) -> Result<Continuity, Failure> {
    sub.subscribe(BUS)?;
    let members: Vec<String> = cmd("PUBSUB")
        .arg("CHANNELS")
        .arg("fixture.producers.*")
        .query(control)?;
    let epochs = members
        .iter()
        .map(|name| {
            let (_, epoch) = name.rsplit_once('.').ok_or("missing epoch")?;
            Ok::<_, Failure>([epoch.parse::<u8>()?; 16])
        })
        .collect::<Result<Vec<_>, _>>()?;
    check(Continuity::subscribed(Instant::now(), TTL, 2, epochs))
}

fn heartbeat(sub: &mut PubSub<'_>) -> Result<(u8, u64), Failure> {
    let msg = sub.get_message()?.get_payload::<String>()?;
    let (epoch, seq) = msg.split_once(':').ok_or("bad heartbeat")?;
    let id = epoch.parse::<u8>()?;
    Ok((id, seq.parse()?))
}

fn observe(sub: &mut PubSub<'_>, health: &mut Continuity) -> Result<u8, Failure> {
    let (id, seq) = heartbeat(sub)?;
    check(health.observe(Instant::now(), [id; 16], seq))?;
    Ok(id)
}

fn main() -> Result<(), Failure> {
    let port = env::args()
        .nth(1)
        .ok_or("missing fixture port")?
        .parse::<u16>()?;
    if let Some(path) = env::args_os().nth(2) {
        return writer(port, Path::new(&path));
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("state");
    let mut control = connect(port)?;
    let mut receiver = connect(port)?;
    let mut sub = receiver.as_pubsub();
    let mut health = subscribe(&mut control, &mut sub)?;
    assert!(check(health.ready(Instant::now()))?);
    let mut child = Command::new(env::current_exe()?)
        .arg(port.to_string())
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    assert_eq!(observe(&mut sub, &mut health)?, 1);
    let mut late_receiver = connect(port)?;
    let mut late = late_receiver.as_pubsub();
    let mut late_health = subscribe(&mut control, &mut late)?;
    assert!(!check(late_health.ready(Instant::now()))?);
    let started = Instant::now();
    while started.elapsed() <= TTL {
        assert_eq!(observe(&mut sub, &mut health)?, 1);
        assert_eq!(observe(&mut late, &mut late_health)?, 1);
    }
    assert!(check(late_health.ready(Instant::now()))?);
    assert!(!path.exists());
    writeln!(child.stdin.as_mut().ok_or("stdin missing")?, "commit")?;
    let mut line = String::new();
    io::BufReader::new(child.stdout.take().ok_or("stdout missing")?).read_line(&mut line)?;
    assert_eq!(line, "stored\n");
    child.kill()?;
    child.wait()?;

    // The replacement stays healthy on both open subscriptions. Drain any
    // queued beats from the dead writer before counting the loss interval.
    let mut live = connect(port)?;
    let mut replacement = live.as_pubsub();
    replacement.subscribe("fixture.producers.2")?;
    publish(&mut control, 2, 0)?;
    while observe(&mut sub, &mut health)? != 2 {}
    while observe(&mut late, &mut late_health)? != 2 {}
    let since = Instant::now();
    let mut seq = 0;
    loop {
        std::thread::sleep(TICK);
        seq += 1;
        publish(&mut control, 2, seq)?;
        assert_eq!(heartbeat(&mut sub)?, (2, seq));
        assert_eq!(heartbeat(&mut late)?, (2, seq));
        let now = Instant::now();
        assert!(now.duration_since(since) < TTL * 2);
        let first = health.observe(now, [2; 16], seq);
        let second = late_health.observe(now, [2; 16], seq);
        if first == Err(Gap::Expired) && second == Err(Gap::Expired) {
            break;
        }
        if first != Err(Gap::Expired) {
            check(first)?;
        }
        if second != Err(Gap::Expired) {
            check(second)?;
        }
    }
    let mut receiver = connect(port)?;
    let mut fresh = receiver.as_pubsub();
    let mut restored = subscribe(&mut control, &mut fresh)?;
    assert!(!check(restored.ready(Instant::now()))?);
    publish(&mut control, 2, seq + 1)?;
    assert_eq!(observe(&mut fresh, &mut restored)?, 2);
    assert!(check(restored.ready(Instant::now()))?);
    let mut scope = Refresh::default();
    assert!(scope.request());
    assert_eq!(fs::read_to_string(&path)?, "committed");
    assert!(!scope.finished());
    assert_eq!(cmd("DBSIZE").query::<usize>(&mut control)?, 0);
    Ok(())
}
