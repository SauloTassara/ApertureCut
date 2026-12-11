use aperture_native::{Access,Policy,Gateway,GatewayConfig,gateway::router};
use axum::{Router,body::Body,http::{Request,StatusCode}};
use http_body_util::BodyExt;
use rmcp::{ServerHandler,ErrorData,RoleServer,model::{CallToolRequestParams,CallToolResponse,CallToolResult,ContentBlock as Content,ListToolsResult,PaginatedRequestParams,ServerCapabilities,ServerConfig,Tool},service::RequestContext};
use serde_json::{json,Value};
use std::sync::{Arc,atomic::{AtomicU64,Ordering}};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const TOKEN:&str="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HOST:&str="127.0.0.1:19790";

#[derive(Clone,Default)]
struct MockEditor {started: Arc<tokio::sync::Notify>,edits:Arc<AtomicU64>,race:Arc<std::sync::atomic::AtomicBool>,slow:Arc<std::sync::atomic::AtomicBool>,cancelled:Arc<std::sync::atomic::AtomicBool>}
impl ServerHandler for MockEditor{
    fn get_info(&self)->ServerConfig{ServerConfig::new(ServerCapabilities::builder().enable_tools().build())}
    async fn list_tools(&self,_:Option<PaginatedRequestParams>,_:RequestContext<RoleServer>)->Result<ListToolsResult,ErrorData>{
        let tools:Vec<Tool>=["doc_inspect","command_run","ui_control","render_frame"].iter().map(|name|serde_json::from_value(json!({
            "name":name,"description":"Synthetic editor test tool","inputSchema":{"type":"object","properties":{"id":{"type":"string"},"params":{"type":"object"}}}
        })).unwrap()).collect();
        Ok(ListToolsResult::with_all_items(tools))
    }
    async fn call_tool(&self,req:CallToolRequestParams,ctx:RequestContext<RoleServer>)->Result<CallToolResponse,ErrorData>{
        let reply=match req.name.as_ref(){
            "doc_inspect"|"aperture_internal_snapshot"=>json!({"project":{"id":123},"sequence":{"id":1,"duration":2540160000000_i64,"edits":self.edits.load(Ordering::SeqCst)},"apertureGuard":{"edits":self.edits.load(Ordering::SeqCst)}}),
            "render_frame" => {
                use base64::{Engine as _, engine::general_purpose::STANDARD};
                let args = req.arguments.as_ref().unwrap();
                assert_eq!(args["max_side"], 160);
                let seconds = args["seconds"].as_f64().unwrap();
                if self.race.swap(false,Ordering::SeqCst) {
                    self.edits.fetch_add(1,Ordering::SeqCst);
                }
                if self.slow.load(Ordering::SeqCst) {
                    ctx.ct.cancelled().await;
                }
                if seconds == 5.0 {
                    return Ok(CallToolResult::error(vec![Content::text("no media")]).into());
                }
                let mut png_bytes = vec![];
                if seconds != 4.0 {
                    let (w, h) = if seconds == 6.0 { (161, 80) } else { (160, 80) };
                    let mut enc = png::Encoder::new(&mut png_bytes,w,h);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let mut writer = enc.write_header().unwrap();
                    let mut pixels = vec![];
                    for _ in 0..h {
                        for x in 0..w {
                            let red = (x < w / 2) != (seconds == 2.0);
                            pixels.extend(if red { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
                        }
                    }
                    writer.write_image_data(&pixels).unwrap();
                }
                return Ok(CallToolResult::success(vec![Content::image(STANDARD.encode(png_bytes),"image/png")]).into());
            }
            "aperture_internal_execute"=>{
                let envelope=Value::Object(req.arguments.clone().unwrap_or_default());
                if self.race.swap(false,Ordering::SeqCst){self.edits.fetch_add(1,Ordering::SeqCst);}
                if self.slow.load(Ordering::SeqCst){
                    self.started.notify_one();
                    ctx.ct.cancelled().await;
                    self.cancelled.store(true,Ordering::SeqCst);
                    return Ok(CallToolResult::error(vec![Content::text("cancelled")]).into());
                }
                if envelope["expected"]["edits"].as_u64()!=Some(self.edits.load(Ordering::SeqCst)){
                    return Ok(CallToolResult::error(vec![Content::text("stale GUI revision")]).into());
                }
                let req=CallToolRequestParams::new(envelope["tool"].as_str().unwrap_or_default().to_owned())
                    .with_arguments(envelope["arguments"].as_object().cloned().unwrap_or_default());
                self.edits.fetch_add(1,Ordering::SeqCst);
                if req.name == "media_import" {
                    let args = req.arguments.as_ref().unwrap();
                    assert_eq!(args["apertureExplicitFilesOnly"], true);
                    let partial = json!({"items":[1],"partial":true,"importedInputs":1,
                        "failedInputs":[{"index":1,"path":args["paths"][1]}],"errors":["unreadable media"]});
                    return Ok(CallToolResult::error(vec![Content::text(partial.to_string())]).into());
                }
                if req.arguments.as_ref().and_then(|a|a.get("id")).and_then(Value::as_str)==Some("synthetic.partial"){
                    return Ok(CallToolResult::error(vec![Content::text("synthetic failure after mutation")]).into())
                }
                if req.arguments.as_ref().and_then(|a|a.get("id")).and_then(Value::as_str)==Some("file.exportMedia") {
                    let params=&req.arguments.as_ref().unwrap()["params"];
                    assert_eq!(params["apertureNoOverwrite"],true);
                    let path = std::path::Path::new(params["path"].as_str().unwrap());
                    std::fs::write(path, b"synthetic export").unwrap();
                    if path.ends_with("unavailable.mp4") {
                        std::fs::rename(path, path.with_file_name("moved.mp4")).unwrap();
                        return Ok(CallToolResult::error(vec![Content::text("destination no longer present at delivery")]).into());
                    }
                }
                json!({"applied":true,"edits":self.edits.load(Ordering::SeqCst)})
            },
            _=>json!({"mock":true})
        };
        Ok(CallToolResult::success(vec![Content::text(reply.to_string())]).into())
    }
}

fn app(editor:MockEditor,access:Access)->Router{
    router(Gateway::new(editor,Policy::new(access,vec![]).unwrap()),GatewayConfig{port:19790,bearer:TOKEN.into()},CancellationToken::new()).unwrap()
}
async fn call(app:&Router,id:i64,method:&str,params:Value)->Value{
    let request=Request::builder().method("POST").uri("/mcp").header("host",HOST)
        .header("authorization",format!("Bearer {TOKEN}"))
        .header("content-type","application/json")
        .header("accept","application/json, text/event-stream")
        .body(Body::from(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string())).unwrap();
    let response=app.clone().oneshot(request).await.unwrap();
    let status=response.status();
    let bytes=response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap_or_else(|_|panic!("expected JSON: {}",String::from_utf8_lossy(&bytes)))
}
async fn init(app:&Router){
    let reply=call(app,1,"initialize",json!({"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1"}})).await;
    assert_eq!(reply["result"]["serverInfo"]["name"],"Premiere", "{reply}");
}
async fn tool(app:&Router,id:i64,name:&str,args:Value)->Value{
    let response=call(app,id,"tools/call",json!({"name":name,"arguments":args})).await;
    assert!(response.get("error").is_none(),"RPC error: {response}");
    response["result"].clone()
}
fn data(reply:&Value)->Value{
    serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap()
}
#[tokio::test]
async fn protocol_discovery_filters_tools_and_names_server_premiere(){
    let app=app(MockEditor::default(),Access::Inspect);
    init(&app).await;
    let r=call(&app,2,"tools/list",json!({})).await;
    let names:Vec<_>=r["result"]["tools"].as_array().unwrap().iter().map(|t|t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"premiere_visual_search"));
    assert!(names.contains(&"premiere_plan_dialogue_cuts"));
    assert!(names.contains(&"doc_inspect"));
    assert!(!names.contains(&"command_run"));
    assert!(!names.contains(&"ui_control"));
    assert!(!names.contains(&"premiere_cancel"));
}
#[tokio::test]
async fn two_clients_share_receipts_and_stale_guard(){
    let editor=MockEditor::default();let count=editor.edits.clone();
    let app=app(editor,Access::Full);
    init(&app).await;
    let s=data(&tool(&app,2,"premiere_snapshot",json!({})).await);
    let edit=json!({"id":"timeline.place","params":{"item":1},"operation_id":"synthetic-edit-1","expected_revision":s["revision"]});
    let a=tool(&app,3,"command_run",edit.clone()).await;
    let b=tool(&app,4,"command_run",edit.clone()).await;
    assert_eq!(data(&a),data(&b));assert_eq!(count.load(Ordering::SeqCst),1);
    let mut stale=edit.clone();stale["operation_id"]=json!("synthetic-edit-2");
    let r=tool(&app,5,"command_run",stale).await;
    assert_eq!(r["isError"],true);assert_eq!(count.load(Ordering::SeqCst),1);
    let receipt=data(&tool(&app,6,"premiere_receipt",json!({"operation_id":"synthetic-edit-1"})).await);
    assert_eq!(receipt["outcome"],"complete");
    assert!(receipt["result"].is_object());
}
#[tokio::test]
async fn uncertain_application_result_is_not_replayed(){
    let editor=MockEditor::default();let count=editor.edits.clone();
    let app=app(editor,Access::Full);init(&app).await;
    let s=data(&tool(&app,2,"premiere_snapshot",json!({})).await);
    let args=json!({"id":"synthetic.partial","operation_id":"uncertain-edit-1","expected_revision":s["revision"]});
    assert_eq!(tool(&app,3,"command_run",args.clone()).await["isError"],true);
    assert_eq!(tool(&app,4,"command_run",args).await["isError"],true);
    assert_eq!(count.load(Ordering::SeqCst),1);
    let receipt=data(&tool(&app,5,"premiere_receipt",json!({"operation_id":"uncertain-edit-1"})).await);
    assert_eq!(receipt["outcome"],"unknown");
}
#[tokio::test]
async fn manual_edit_between_preflight_and_dispatch_is_rejected(){
    let editor=MockEditor::default();
    let count=editor.edits.clone();let race=editor.race.clone();
    let app=app(editor,Access::Full);init(&app).await;
    let s=data(&tool(&app,2,"premiere_snapshot",json!({})).await);
    race.store(true,Ordering::SeqCst);
    let r=tool(&app,3,"command_run",json!({"id":"timeline.place","params":{"item":1},"operation_id":"manual-race-01","expected_revision":s["revision"]})).await;
    assert_eq!(r["isError"],true);
    assert_eq!(count.load(Ordering::SeqCst),1,"only the manual edit was applied");
}

#[tokio::test]
async fn timeout_signals_cancellation_before_recording_uncertain_outcome(){
    let editor=MockEditor::default();
    editor.slow.store(true,Ordering::SeqCst);
    let cancelled=editor.cancelled.clone();
    let handler=Gateway::new(editor,Policy::new(Access::Full,vec![]).unwrap()).with_deadline(std::time::Duration::from_millis(25));
    let app=router(handler,GatewayConfig{port:19790,bearer:TOKEN.into()},CancellationToken::new()).unwrap();
    init(&app).await;
    let s=data(&tool(&app,2,"premiere_snapshot",json!({})).await);
    let r=tool(&app,3,"command_run",json!({"id":"timeline.place","params":{},"operation_id":"timeout-0001","expected_revision":s["revision"]})).await;
    assert_eq!(r["isError"],true);
    assert!(cancelled.load(Ordering::SeqCst));
    let receipt=data(&tool(&app,4,"premiere_receipt",json!({"operation_id":"timeout-0001"})).await);
    assert_eq!(receipt["outcome"],"unknown");
}

#[tokio::test]
async fn auth_and_host_origin_validation(){
    let app=app(MockEditor::default(),Access::Inspect);
    for (host,auth,origin,status) in [
        (HOST,None,None,StatusCode::UNAUTHORIZED),
        ("evil.example",Some(TOKEN),None,StatusCode::FORBIDDEN),
        (HOST,Some(TOKEN),Some("https://evil.example"),StatusCode::FORBIDDEN),
        (HOST,Some(TOKEN),None,StatusCode::OK)
    ]{
        let mut r=Request::builder().uri("/health").header("host",host);
        if let Some(auth)=auth{r=r.header("authorization",format!("Bearer {auth}"));}
        if let Some(origin)=origin{r=r.header("origin",origin);}
        assert_eq!(app.clone().oneshot(r.body(Body::empty()).unwrap()).await.unwrap().status(),status);
    }
}

#[tokio::test]
async fn successful_export_receipt_replays_even_after_output_exists(){
    let dir=tempfile::tempdir().unwrap();
    let root=dir.path().canonicalize().unwrap();
    let path=root.join("movie.mp4");
    let editor=MockEditor::default();let count=editor.edits.clone();
    let policy=Policy::new(Access::Project,vec![root]).unwrap();
    let app=router(Gateway::new(editor,policy),GatewayConfig{port:19790,bearer:TOKEN.into()},CancellationToken::new()).unwrap();
    init(&app).await;
    let s=data(&tool(&app,2,"premiere_snapshot",json!({})).await);
    let args=json!({"id":"file.exportMedia","params":{"path":path,"format":"h264"},"operation_id":"safe-export-1","expected_revision":s["revision"]});
    let first=tool(&app,3,"command_run",args.clone()).await;
    assert_ne!(first["isError"],true);
    assert!(path.is_file());
    let again=tool(&app,4,"command_run",args.clone()).await;
    assert_eq!(data(&first),data(&again));
    assert_eq!(count.load(Ordering::SeqCst),1);
    assert_eq!(std::fs::read(&path).unwrap(),b"synthetic export");
    // The user can move a delivered file later; the original receipt remains historical.
    let archived = path.with_file_name("archived.mp4");
    std::fs::rename(&path, &archived).unwrap();
    let historical = tool(&app, 5, "command_run", args).await;
    assert_eq!(data(&first), data(&historical));
    assert!(!path.exists());
    assert_eq!(std::fs::read(archived).unwrap(), b"synthetic export");
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn closed_http_socket_cancels_dispatched_work() {
    use tokio::io::AsyncWriteExt;
    use std::time::Duration;
    let editor = MockEditor::default();
    editor.slow.store(true, Ordering::SeqCst);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let gateway = Gateway::new(editor.clone(), Policy::new(Access::Full, vec![]).unwrap());
    let app = router(gateway, GatewayConfig { port: addr.port(), bearer: TOKEN.into() }, CancellationToken::new()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let message = |id, name, args| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}});
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let snap: Value = client.post(format!("http://{addr}/mcp")).bearer_auth(TOKEN)
        .header("accept","application/json, text/event-stream")
        .json(&message(1, "premiere_snapshot", json!({}))).send().await.unwrap().json().await.unwrap();
    let rev = data(&snap["result"])["revision"].clone();
    let body = message(2, "command_run", json!({"id":"timeline.place","expected_revision":rev,"operation_id":"disconnect-1"})).to_string();
    let request = format!("POST /mcp HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {TOKEN}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), editor.started.notified()).await.unwrap();
    drop(stream);
    tokio::time::timeout(Duration::from_secs(5), async {
        while !editor.cancelled.load(Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(10)).await; }
    }).await.expect("disconnected request still owns a running mutation");
    server.abort();
}

#[tokio::test]
async fn restricted_receipt_lookup_preserves_status_without_legacy_body() {
    use aperture_native::receipts::{Ledger, Outcome, Reservation};
    let mut ledger = Ledger::new();
    assert_eq!(ledger.reserve("historical-op", "fingerprint"), Reservation::New);
    ledger.finish("historical-op", Outcome::Complete, Some(json!({"old":"result"}))).unwrap();
    assert_eq!(ledger.reserve_scoped("previous-full", "fingerprint", Some("previous scope".into())), Reservation::New);
    ledger.finish("previous-full", Outcome::Complete, Some(json!({"previous":"scope result"}))).unwrap();
    let gateway = Gateway::with_ledger(MockEditor::default(), Policy::new(Access::Inspect, vec![]).unwrap(), ledger);
    let app = router(gateway, GatewayConfig { port:19790, bearer:TOKEN.into() }, CancellationToken::new()).unwrap();
    for id in ["historical-op", "previous-full"] {
        let receipt = data(&tool(&app, 1, "premiere_receipt", json!({"operation_id":id})).await);
        assert_eq!(receipt["outcome"], "complete");
        assert!(receipt["result"].is_null());
    }
}

// Use a synthetic editor here; the guarded GUI and real writer have independent regressions
// in the fork. These tests cover the HTTP error surface and the on-disk receipt boundary.
#[tokio::test]
async fn partial_import_and_undelivered_export_are_not_replayed_after_restart() {
    use aperture_native::receipts::Ledger;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let journal = root.join("receipts.jsonl");
    let good = root.join("one.wav");
    let bad = root.join("broken.wav");
    std::fs::write(&good, b"synthetic accepted input").unwrap();
    std::fs::write(&bad, b"synthetic rejected input").unwrap();
    let editor = MockEditor::default();
    let open = || {
        let policy = Policy::new(Access::Project, vec![root.clone()]).unwrap();
        let gateway = Gateway::with_ledger(editor.clone(), policy, Ledger::open(&journal).unwrap());
        router(
            gateway,
            GatewayConfig {
                port: 19790,
                bearer: TOKEN.into(),
            },
            CancellationToken::new(),
        )
        .unwrap()
    };
    let cases = [
        (
            "partial-import",
            "media_import",
            json!({"paths":[good,bad]}),
        ),
        (
            "lost-delivery",
            "command_run",
            json!({"id":"file.exportMedia","params":{"path":root.join("unavailable.mp4"),"format":"h264"}}),
        ),
    ];
    for (i, (id, name, mut args)) in cases.into_iter().enumerate() {
        let app = open();
        init(&app).await;
        let snapshot = data(&tool(&app, 2, "premiere_snapshot", json!({})).await);
        args["operation_id"] = json!(id);
        args["expected_revision"] = snapshot["revision"].clone();
        let first = tool(&app, 3, name, args.clone()).await;
        assert_eq!(first["isError"], true, "{first}");
        if name == "media_import" {
            let partial = data(&first);
            assert_eq!(partial["partial"], true);
            assert_eq!(partial["items"], json!([1]));
            assert_eq!(partial["failedInputs"][0]["path"], json!(bad));
        } else {
            assert!(!root.join("unavailable.mp4").exists());
            assert_eq!(
                std::fs::read(root.join("moved.mp4")).unwrap(),
                b"synthetic export"
            );
        }
        assert_eq!(tool(&app, 4, name, args.clone()).await["isError"], true);
        drop(app);

        let reopened = open();
        init(&reopened).await;
        let receipt =
            data(&tool(&reopened, 5, "premiere_receipt", json!({"operation_id":id})).await);
        assert_eq!(receipt["outcome"], "unknown", "{receipt}");
        assert_eq!(receipt["result"]["content"], first["content"]);
        assert_eq!(tool(&reopened, 6, name, args).await["isError"], true);
        assert_eq!(editor.edits.load(Ordering::SeqCst), i as u64 + 1);
    }
}

#[tokio::test]
async fn visual_search_ranks_composition_and_never_sends_frames_or_mutates() {
    let editor = MockEditor::default();
    let changes = editor.edits.clone();
    let race = editor.race.clone();
    let app = app(editor,Access::Inspect);
    init(&app).await;
    let args = json!({"reference_seconds":0.0,"sample_seconds":[2,3,1],"limit":2});
    let matches = data(&tool(&app,2,"premiere_visual_search",args.clone()).await);
    assert_eq!(matches["mutated"],false);
    assert_eq!(matches["compared"],3);
    assert_eq!(matches["matches"],json!([{"seconds":1.0,"similarity":1.0},{"seconds":3.0,"similarity":1.0}]));
    assert!(!matches.to_string().contains("image"));
    let rev = data(&tool(&app,3,"premiere_visual_search",
        json!({"reference_seconds":0,"sample_seconds":[2]})).await);
    // Same global colours, flipped composition.
    assert!(rev["matches"][0]["similarity"].as_f64().unwrap() < 0.35);
    assert_eq!(changes.load(Ordering::SeqCst),0);
    race.store(true, Ordering::SeqCst);
    let changed = tool(&app,4,"premiere_visual_search",args).await;
    assert_eq!(changed["isError"],true);
    assert!(changed["content"][0]["text"].as_str().unwrap().contains("editor changed"));
}

#[tokio::test]
async fn visual_search_rejects_bad_frames_times_and_stalls() {
    let editor = MockEditor::default();
    let slow = editor.slow.clone();
    let handler = Gateway::new(editor,Policy::new(Access::Project,vec![]).unwrap())
        .with_deadline(std::time::Duration::from_millis(100));
    let app = router(handler,GatewayConfig{port:19790,bearer:TOKEN.into()},CancellationToken::new()).unwrap();
    init(&app).await;
    let mut id = 2;
    for samples in [json!([]),json!([0]),json!([-1]),json!([1,1]),json!([4]),json!([5]),
        json!([6]),json!([10]),json!((1..26).collect::<Vec<_>>())] {
        let bad = tool(&app,id,"premiere_visual_search",json!({"reference_seconds":0,"sample_seconds":samples})).await;
        assert_eq!(bad["isError"],true,"{bad}");
        id += 1;
    }
    slow.store(true,Ordering::SeqCst);
    let stalled = tool(&app,id,"premiere_visual_search",json!({"reference_seconds":0,"sample_seconds":[1]})).await;
    assert_eq!(stalled["isError"],true);
    assert!(stalled["content"][0]["text"].as_str().unwrap().contains("timed out"));
}
