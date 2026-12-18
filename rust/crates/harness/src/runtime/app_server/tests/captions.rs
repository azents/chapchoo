//! Exercise the production JSONL reader and capture boundary, not just the decoder.
use super::*;
use crate::runtime::{NativeContext, observations::Observations};

fn notification(method: &str, params: Value) -> Value {
    json!({"method": format!("thread/realtime/{method}"), "params": params})
}

#[tokio::test]
async fn caption_stream_is_bound_volatile_and_independent_from_work() -> TestResult {
    tokio::time::timeout(Duration::from_secs(10), async {
        let saved = tempfile::tempdir()?;
        let storage = crate::NativeStorage::open(saved.path())?;
        let capture = crate::CaptureLog::create(&storage)?;
        let observed = Arc::new(Observations::default());
        let (own, peer) = duplex(16 * 1024);
        let (read, write) = split(own);
        let done = CancellationToken::new();
        let (connection, driver) =
            Connection::connect(read, write, done.clone(), capture.clone(), observed.clone());
        let driver = tokio::spawn(driver);
        let (read, mut write) = split(peer);
        let mut input = FramedRead::new(read, LinesCodec::new());
        let setup = async {
            while let Some(line) = input.next().await {
                let req: Value = serde_json::from_str(&line?)?;
                let method = req["method"].as_str().ok_or("Missing method")?;
                let result = match method {
                    "initialized" => continue,
                    "initialize" | "thread/name/set" => json!({}),
                    "thread/start" => json!({"thread":{"id":"root"},"model":"fixture"}),
                    "model/list"
                    | "permissionProfile/list"
                    | "experimentalFeature/list"
                    | "mcpServerStatus/list" => json!({"data":[],"nextCursor":null}),
                    "configRequirements/read" => json!({"requirements":null}),
                    _ => return Err("Unexpected RPC".into()),
                };
                send(&mut write, json!({"id":req["id"],"result":result})).await?;
                if method == "mcpServerStatus/list" {
                    return Ok(());
                }
            }
            Err::<(), Box<dyn std::error::Error>>("Missing setup".into())
        };
        let cwd = storage.workspace();
        let (opened, setup) = tokio::join!(
            connection.open(&cwd, &NativeContext::New, &[], None, true),
            setup
        );
        setup?;
        let thread = opened?;
        let target = observed.current()?.target.ok_or("Missing root")?;
        let context = crate::NativeVoiceContext {
            prompt: "You are the fixture Agent".to_owned(),
            items: vec![crate::NativeVoiceItem {
                role: crate::NativeVoiceRole::Assistant,
                text: "The second option is Friday.".to_owned(),
            }],
        };
        let (held, lifetime) = tokio::sync::oneshot::channel();
        let (retired, mut closed) = tokio::sync::watch::channel(true);
        let (shadowed_holder, shadowed_lifetime) = tokio::sync::oneshot::channel();
        let shadowed = thread.checked_voice_offer(
            target.clone(),
            "shadowed".into(),
            zeroize::Zeroizing::new("fixture offer".into()),
            crate::NativeVoiceContext { prompt: "Fixture policy".into(), items: Vec::new() },
            shadowed_lifetime,
            retired.clone(),
        )?;
        let config: Value = serde_json::from_str(&input.next().await.ok_or("Missing config read")??)?;
        assert_eq!(config["method"], "config/read");
        send(&mut write, json!({"id": config["id"], "result": {
            "config": {"experimental_realtime_ws_backend_prompt": "Conflicting policy"}
        }})).await?;
        assert!(shadowed.await.is_err());
        drop(shadowed_holder);
        let answer = thread.offer(&target, "physical-first".into(), "fixture offer", &context, lifetime, Some(retired))?;
        let start: Value = serde_json::from_str(&input.next().await.ok_or("Missing realtime start")??)?;
        assert_eq!(start["method"], "thread/realtime/start");
        assert_eq!(start["params"]["threadId"], "root");
        assert_eq!(start["params"]["transport"], json!({"type":"webrtc","sdp":"fixture offer"}));
        assert_eq!(start["params"]["clientManagedHandoffs"], false);
        assert_eq!(start["params"]["includeStartupContext"], false);
        assert_eq!(start["params"]["flushTranscriptTailOnSessionEnd"], true);
        assert_eq!(start["params"]["prompt"], "You are the fixture Agent");
        assert_eq!(start["params"]["initialItems"], json!([{"role":"assistant","text":"The second option is Friday."}]));
        send(&mut write, json!({"id":start["id"],"result":{}})).await?;
        for (method,params) in [
            ("sdp",json!({"threadId":"root","sdp":"premature answer"})),
            ("started",json!({"threadId":"root","realtimeSessionId":"physical-first","version":"v3"})),
            ("sdp",json!({"threadId":"other","sdp":"foreign answer"})),
            ("sdp",json!({"threadId":"root","sdp":"right answer"})),
        ] {send(&mut write,notification(method,params)).await?;}
        assert!(answer.await?.as_str()=="right answer");
        drop(held);
        let stop:Value=serde_json::from_str(&input.next().await.ok_or("Missing realtime stop")??)?;
        assert_eq!(stop["method"],"thread/realtime/stop");
        assert_eq!(stop["params"],json!({"threadId":"root"}));
        send(&mut write,json!({"id":stop["id"],"error":{"code":-32603,"message":"fixture"}})).await?;
        let retry:Value=serde_json::from_str(&input.next().await.ok_or("Missing original-wire stop retry")??)?;
        assert_eq!(retry["method"],"thread/realtime/stop");
        assert_eq!(retry["params"],stop["params"]);
        send(&mut write,json!({"id":retry["id"],"result":{}})).await?;
        assert!(!*closed.borrow());
        assert!(thread.offer(&target,"next".into(),"fixture offer",&context,tokio::sync::oneshot::channel().1,None).is_err());
        send(&mut write,notification("item/completed",json!({"threadId":"root","item":{"id":"end","type":"realtimeSessionClosed","realtimeSessionId":"physical-first"}}))).await?;
        send(&mut write,notification("closed",json!({"threadId":"root"}))).await?;
        // A distinct request/response traverses the same ordered reader.
        send(&mut write,json!({"id":"barrier","method":"fixture/barrier","params":{"threadId":"root"}})).await?;
        let fence:Value=serde_json::from_str(&input.next().await.ok_or("Missing barrier")??)?;
        assert_eq!(fence["id"],"barrier");
        closed.wait_for(|retired| *retired).await?;
        let (_held, life) = tokio::sync::oneshot::channel();
        let rejected=thread.offer(&target,"next".into(),"new offer",&context,life,None)?;
        let next:Value=serde_json::from_str(&input.next().await.ok_or("Missing successor")??)?;
        assert_eq!(next["method"],"thread/realtime/start");
        assert_eq!(next["params"]["realtimeSessionId"],"next");
        send(&mut write,json!({"id":next["id"],"error":{"code":-32602,"message":"fixture"}})).await?;
        assert!(rejected.await.is_err());
        // The pinned core may acknowledge enqueue but fail preparation before
        // creating a session. In that case detach emits only closed(requested).
        let (failed_holder, life) = tokio::sync::oneshot::channel();
        let failed = thread.offer(&target, "preparation".into(), "fixture", &context, life, None)?;
        let request:Value=serde_json::from_str(&input.next().await.ok_or("Missing preparation start")??)?;
        send(&mut write,json!({"id":request["id"],"result":{}})).await?;
        send(&mut write,notification("error",json!({"threadId":"root","message":"fixture"}))).await?;
        assert!(failed.await.is_err());
        drop(failed_holder);
        let stop:Value=serde_json::from_str(&input.next().await.ok_or("Missing failed preparation stop")??)?;
        assert_eq!(stop["method"],"thread/realtime/stop");
        send(&mut write,json!({"id":stop["id"],"result":{}})).await?;
        send(&mut write,notification("closed",json!({"threadId":"root","reason":"requested"}))).await?;
        let (holder, after) = loop {
            let (holder, life) = tokio::sync::oneshot::channel();
            match thread.offer(&target, "after-preparation".into(), "fixture", &context, life, None) {
                Ok(pending) => break (holder, pending),
                Err(crate::Error::NotAdmitted) => tokio::task::yield_now().await,
                Err(e) => return Err(e.into()),
            }
        };
        let next:Value=serde_json::from_str(&input.next().await.ok_or("Missing explicit retry")??)?;
        assert_eq!(next["params"]["realtimeSessionId"],"after-preparation");
        send(&mut write,json!({"id":next["id"],"error":{"code":-32602,"message":"fixture"}})).await?;
        assert!(after.await.is_err());
        drop(holder);
        assert!(capture.is_empty()?);
        let mut wrong = target.clone();
        wrong.native_session = NativeConversationId::parse("different".into())?;
        assert!(thread.watch_captions(&wrong, "call".into()).is_err());
        let mut feed = thread.watch_captions(&target, "call".into())?;
        assert!(thread.watch_captions(&target, "other".into()).is_err());
        for event in [
            notification(
                "started",
                json!({"threadId":"root","realtimeSessionId":"call","version":"v3"}),
            ),
            notification(
                "item/started",
                json!({"threadId":"root","item":{
                "realtimeSessionId":"call","id":"item","type":"frame",
                "channels":{"voice_transcript":{"role":"user","text":""}}}}),
            ),
            notification(
                "item/transcript/delta",
                json!({"threadId":"foreign","itemId":"item","delta":"foreign"}),
            ),
            notification(
                "item/transcript/delta",
                json!({"threadId":"root","itemId":"item","delta":"volatile marker"}),
            ),
            notification(
                "transcript/done",
                json!({"threadId":"root","role":"user","text":"unbound marker"}),
            ),
            notification(
                "outputAudio/delta",
                json!({"threadId":"root","audio":{"data":"synthetic"}}),
            ),
        ] {
            send(&mut write, event).await?;
        }
        feed.changed().await?;
        {
            let window = feed.borrow_and_update();
            let caption = window.segments().first().ok_or("Missing caption")?;
            assert_eq!(caption.speaker, crate::CaptionSpeaker::User);
            assert_eq!(caption.text, "volatile marker");
        }
        // A terminal session item can be the last delivered fact. Do not
        // depend on a subsequent thread-scoped close to retire the window.
        send(&mut write,notification("item/completed", json!({"threadId":"root","item":{
            "id":"terminal","type":"realtimeSessionClosed","realtimeSessionId":"call","outcome":"failed"
        }}))).await?;
        while feed.changed().await.is_ok() {}
        assert_eq!(feed.borrow().segments()[0].text, "volatile marker");
        assert!(capture.is_empty()?);
        assert!(observed.current()?.work.is_none());
        observed.enable_normal_endings()?;
        // Leave the receiver idle until the ordinary turn-start barrier has
        // passed. A burst before playback must not poison the caption window.
        let stalled = thread.watch_captions(&target, "busy".into())?;
        for event in [
            notification("started", json!({"threadId":"root","realtimeSessionId":"busy","version":"v3"})),
            notification("item/started", json!({"threadId":"root","item":{
                "realtimeSessionId":"busy","id":"seg","type":"transcriptSegment","role":"user","text":""}})),
        ] {send(&mut write,event).await?;}
        for _ in 0..17 {
            send(&mut write, notification("item/transcript/delta", json!({"threadId":"root","itemId":"seg","delta":"x"}))).await?;
        }
        send(
            &mut write,
            json!({"method":"turn/started","params":{
                "threadId":"root","turn":{"id":"work","status":"inProgress"}
            }}),
        )
        .await?;
        while observed.current()?.work.is_none() {
            observed.wait_change().await;
        }
        assert_eq!(stalled.borrow().segments()[0].text,"x".repeat(17));
        assert!(!capture.is_empty()?);
        // The caption feed is independent of ordinary work. Native handoff
        // can carry unfinished speech inside an ordinary user-message item.
        let delegation=json!({"id":"handoff","type":"userMessage","clientId":null,
            "content":[{"type":"text","text":"<realtime_delegation>\n  <input>read fixture</input>\n  <transcript_delta>user: unfinished-marker</transcript_delta>\n</realtime_delegation>"}]});
        let typed=json!({"id":"typed","type":"userMessage","clientId":"typed-input",
            "content":[{"type":"text","text":"ordinary typed marker"}]});
        for i in [&delegation,&typed] {
            for method in ["item/started","item/completed"] {
                send(&mut write,json!({"method":method,"params":{"threadId":"root","turnId":"work","item":i}})).await?;
            }
        }
        send(&mut write,json!({"method":"turn/completed","params":{"threadId":"root",
            "turn":{"id":"work","status":"completed","items":[delegation,typed]}}})).await?;
        while observed.current()?.work.is_some(){observed.wait_change().await;}
        let mut pass=capture.begin(&target.snapshot,None)?;
        let mut bodies=Vec::new();
        while let Some(e)=pass.next_event()? {bodies.push(e.raw);}
        assert!(bodies.iter().all(|b| !b.contains("unfinished-marker") && !b.contains("volatile marker")));
        assert!(bodies.iter().any(|b|b.contains("item/completed") && b.contains("ordinary typed marker")));
        assert!(bodies.iter().any(|b|b.contains("turn/completed") && b.contains("ordinary typed marker")));
        drop(stalled);
        let mut eof = thread.watch_captions(&target,"end".into())?;
        // Keep the LiveThread and command handle alive while the wire exits.
        drop(write);
        drop(input);
        assert!(driver.await?.is_err());
        assert!(eof.changed().await.is_err());
        assert!(thread.watch_captions(&target,"retired".into()).is_err());
        Ok(())
    })
    .await?
}
