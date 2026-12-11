//! Native Streamable HTTP MCP front end for an existing live editor backend.
//! One shared handler and ledger for both local and tunnel clients; never opens
//! another editor/headless session. The revision check is a gateway preflight,
//! not yet an atomic GUI-thread transaction.
use crate::{dialogue::{self, Aggressiveness,Word},policy::Policy,receipts::{self,Ledger,Outcome,Reservation}};
use axum::{Router,extract::{Request,State},middleware::{self,Next},response::{IntoResponse,Response},http::StatusCode,routing::get};
use rmcp::{ErrorData,ServerHandler,RoleServer,model::{CallToolRequestParams,CallToolResponse,CallToolResult,ContentBlock as Content,Implementation,ListToolsResult,PaginatedRequestParams,ServerCapabilities,ServerConfig,Tool},service::RequestContext,transport::streamable_http_server::{StreamableHttpServerConfig,StreamableHttpService,session::local::LocalSessionManager}};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{sync::Arc,time::Duration};
use subtle::ConstantTimeEq;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;

const OWN:&[&str]=&["premiere_snapshot","premiere_receipt","premiere_plan_dialogue_cuts","premiere_media_search"];

#[derive(Clone)]
pub struct Gateway<H:ServerHandler+Clone>{
    inner:H,
    policy:Policy,
    ledger:Arc<Mutex<Ledger>>,
}

impl<H:ServerHandler+Clone> Gateway<H>{
    pub fn new(inner:H,policy:Policy)->Self{Self::with_ledger(inner,policy,Ledger::new())}
    pub fn with_ledger(inner:H,policy:Policy,ledger:Ledger)->Self{Self{inner,policy,ledger:Arc::new(Mutex::new(ledger))}}
    async fn snapshot(&self,ctx:RequestContext<RoleServer>,ledger:&Ledger)->Result<Value,String>{
        let result=self.inner.call_tool(CallToolRequestParams::new("doc_inspect"),ctx).await.map_err(|e|e.to_string())?;
        let CallToolResponse::Complete(r)=result else{return Err("editor did not return a complete document snapshot".into());};
        if r.is_error==Some(true){return Err("live editor document inspection failed".into());}
        let raw=serde_json::to_value(&r).map_err(|e|e.to_string())?;
        let data=if let Some(v)=r.structured_content{v}else{
            let text=raw["content"][0]["text"].as_str().ok_or("editor returned no structured snapshot")?;
            serde_json::from_str(text).map_err(|_|"editor returned an invalid document snapshot")?
        };
        if data.is_null(){return Err("no live document snapshot".into());}
        Ok(json!({"revision":ledger.revision(&data),"document":data,"guard":"gateway_preflight_not_atomic_with_manual_ui"}))
    }
}
fn result(data:Value)->CallToolResponse{
    CallToolResult::success(vec![Content::text(data.to_string())]).into()
}
fn error(msg:impl Into<String>)->CallToolResponse{
    CallToolResult::error(vec![Content::text(msg.into())]).into()
}
fn own_tools()->Result<Vec<Tool>,ErrorData>{
    let defs=[
        json!({"name":"premiere_snapshot","description":"Inspect the real open document and obtain the session-bound revision required by a mutation. Manual UI changes can race the preflight; do not edit simultaneously.","inputSchema":{"type":"object","properties":{},"additionalProperties":false},"annotations":{"readOnlyHint":true}}),
        json!({"name":"premiere_receipt","description":"Look up an operation ID in the durable editor journal. Pending or unknown means inspect first; do not retry blindly.","inputSchema":{"type":"object","properties":{"operation_id":{"type":"string"}},"required":["operation_id"],"additionalProperties":false},"annotations":{"readOnlyHint":true}}),
        json!({"name":"premiere_plan_dialogue_cuts","description":"Plan frame-exact dialogue cuts using the Palmier word-cut algorithm. Selected words are removed; neighbouring words and breathing space are preserved. No edit is performed.","inputSchema":{"type":"object","properties":{"words":{"type":"array","items":{"type":"object","properties":{"start_frame":{"type":"integer"},"end_frame":{"type":"integer"},"selected":{"type":"boolean"}},"required":["start_frame","end_frame","selected"]}},"clip_start":{"type":"integer"},"clip_end":{"type":"integer"},"fps_num":{"type":"integer"},"fps_den":{"type":"integer"},"aggressiveness":{"type":"string","enum":["tight","balanced","loose"]}},"required":["words","clip_start","clip_end","fps_num","fps_den","aggressiveness"],"additionalProperties":false},"annotations":{"readOnlyHint":true}}),
        json!({"name":"premiere_media_search","description":"Search media filenames inside the locally approved project folders. Does not scan the rest of the Mac.","inputSchema":{"type":"object","properties":{"query":{"type":"string","maxLength":256},"limit":{"type":"integer","minimum":1,"maximum":200}},"required":["query"],"additionalProperties":false},"annotations":{"readOnlyHint":true}})
    ];
    defs.into_iter().map(|d|serde_json::from_value(d).map_err(|_|ErrorData::internal_error("invalid built-in tool schema",None))).collect()
}
fn augment(tool:Tool)->Result<Tool,ErrorData>{
    let mut v=serde_json::to_value(tool).map_err(|_|ErrorData::internal_error("cannot serialize tool",None))?;
    let obj=v["inputSchema"].as_object_mut().ok_or_else(||ErrorData::internal_error("tool lacks an object schema",None))?;
    let props=obj.entry("properties").or_insert_with(||json!({})).as_object_mut().ok_or_else(||ErrorData::internal_error("invalid tool properties",None))?;
    props.insert("operation_id".into(),json!({"type":"string","description":"Unique 8–128 character operation identifier. Reuse only for the identical request after a timeout."}));
    props.insert("expected_revision".into(),json!({"type":"string","description":"Revision obtained from premiere_snapshot immediately before this edit."}));
    let req=obj.entry("required").or_insert_with(||json!([])).as_array_mut().ok_or_else(||ErrorData::internal_error("invalid required fields",None))?;
    req.push(json!("operation_id"));req.push(json!("expected_revision"));
    serde_json::from_value(v).map_err(|_|ErrorData::internal_error("cannot augment mutation schema",None))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DialogueArgs {words:Vec<Word>,clip_start:i64,clip_end:i64,fps_num:u32,fps_den:u32,aggressiveness:Aggressiveness}

impl<H:ServerHandler+Clone> ServerHandler for Gateway<H>{
    fn get_info(&self)->ServerConfig{
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("Premiere","0.1.0"))
            .with_instructions("ApertureCut native editor. Only the open editor is controlled. For mutations first call premiere_snapshot; supply its revision and a unique operation_id. Check premiere_receipt after uncertain delivery. Never treat a lost response as proof that an edit failed.")
    }
    async fn list_tools(&self,_:Option<PaginatedRequestParams>,ctx:RequestContext<RoleServer>)->Result<ListToolsResult,ErrorData>{
        let listed=self.inner.list_tools(None,ctx).await?;
        if listed.next_cursor.is_some(){return Err(ErrorData::internal_error("unexpected paginated editor tool list",None));}
        let mut tools=own_tools()?;
        for t in listed.tools {
            let name=t.name.as_ref();
            if OWN.contains(&name)||name.starts_with("aperture_internal_")||!self.policy.can_list(name){continue;}
            tools.push(if self.policy.read_only(name){t}else{augment(t)?});
        }
        Ok(ListToolsResult::with_all_items(tools))
    }
    async fn call_tool(&self,request:CallToolRequestParams,ctx:RequestContext<RoleServer>)->Result<CallToolResponse,ErrorData>{
        let name=request.name.to_string();
        let mut args=Value::Object(request.arguments.unwrap_or_default());
        if serde_json::to_vec(&args).map_or(true,|v|v.len()>1_048_576){return Ok(error("arguments exceed 1 MiB"));}
        if name=="premiere_plan_dialogue_cuts"{
            let a:DialogueArgs=match serde_json::from_value(args){Ok(a)=>a,Err(e)=>return Ok(error(e.to_string()))};
            let gap=match a.aggressiveness.kept_gap_frames(a.fps_num,a.fps_den){Ok(g)=>g,Err(e)=>return Ok(error(e))};
            return Ok(match dialogue::cut_ranges(&a.words,a.clip_start,a.clip_end,gap){
                Ok(r)=>result(json!({"mutated":false,"ranges":r,"keep_gap_frames":gap})),Err(e)=>error(e)
            });
        }
        if name=="premiere_media_search"{
            let q=match args["query"].as_str(){Some(q) if q.len()<=256=>q.to_lowercase(),_=>return Ok(error("invalid query"))};
            let limit=args["limit"].as_u64().unwrap_or(100).clamp(1,200) as usize;
            let policy=self.policy.clone();
            let task=tokio::task::spawn_blocking(move||search_media(&policy,&q,limit));
            return Ok(match task.await{Ok(v)=>result(v),Err(_)=>error("media search failed")});
        }
        // All actual editor calls share one gate. Holding it over the editor response
        // prevents one MCP client's render or edit from racing another MCP client.
        let mut ledger=self.ledger.lock().await;
        if name=="premiere_snapshot"{return Ok(match self.snapshot(ctx,&ledger).await{Ok(v)=>result(v),Err(e)=>error(e)});}
        if name=="premiere_receipt"{
            let id=args["operation_id"].as_str().unwrap_or("");
            return Ok(match ledger.get(id){Some(r)=>result(json!(r)),None=>result(json!({"operation_id":id,"outcome":"not_found_in_journal","session":ledger.session()}))});
        }
        if name.starts_with("aperture_internal_")||!self.policy.can_list(&name){return Ok(error("tool disabled by local operator policy"));}
        if self.policy.read_only(&name){
            // Bound screenshot/frame size; the upstream also validates its typed parameters.
            if matches!(name.as_str(),"render_frame"|"render_preview"|"ui_screenshot"){
                let size=args["max_side"].as_u64().unwrap_or(960);
                if !(160..=1920).contains(&size){return Ok(error("max_side must be between 160 and 1920"));}
            }
            let r=CallToolRequestParams::new(name).with_arguments(args.as_object().cloned().unwrap_or_default());
            return self.inner.call_tool(r,ctx).await;
        }
        let Some(o)=args.as_object_mut()else{return Ok(error("arguments must be an object"));};
        let op=o.remove("operation_id").and_then(|v|v.as_str().map(str::to_owned));
        let rev=o.remove("expected_revision").and_then(|v|v.as_str().map(str::to_owned));
        let Some(op)=op.filter(|s|receipts::valid_id(s))else{return Ok(error("a valid operation_id is required"));};
        let Some(rev)=rev else{return Ok(error("expected_revision from premiere_snapshot is required"));};
        // Bind identity to the original request, not mutable filesystem state.
        let fingerprint=receipts::digest(&json!({"schema":2,"tool":name,"arguments":args,"revision":rev,"access":self.policy.access,"roots":self.policy.roots()}));
        if let Some(old)=ledger.get(&op){
            if old.fingerprint!=fingerprint{return Ok(error("operation_id already belongs to a different request"));}
            if old.outcome==Outcome::Complete
                && let Some(value)=old.result
                    && let Ok(cached)=serde_json::from_value::<CallToolResult>(value){return Ok(cached.into());}
            return Ok(error("operation was dispatched or reserved but its outcome is uncertain; inspect the document and receipt, do not replay"));
        }
        if let Err(e)=self.policy.validate(&name,&mut args){return Ok(error(e));}
        // Do not reserve a stale or failed preflight. The app can be changed by its
        // human operator between this snapshot and dispatch; this is not an atomic CAS.
        let snap=match self.snapshot(ctx.clone(),&ledger).await{Ok(v)=>v,Err(e)=>return Ok(error(e))};
        if snap["revision"].as_str()!=Some(rev.as_str()){return Ok(error("stale document revision; inspect the open editor again"));}
        if ledger.reserve(&op,&fingerprint)!=Reservation::New{return Ok(error("operation ledger is unavailable, full or conflicting"));}
        let req=CallToolRequestParams::new(name).with_arguments(args.as_object().cloned().unwrap_or_default());
        let reply=tokio::time::timeout(Duration::from_secs(600),self.inner.call_tool(req,ctx)).await;
        match reply{
            Ok(Ok(CallToolResponse::Complete(r)))=>{
                // A reported application error can follow a partial mutation.
                // Do not automatically replay it, even if its text says "failed".
                let outcome=if r.is_error==Some(true){Outcome::Unknown}else{Outcome::Complete};
                let stored=serde_json::to_value(&r).ok().filter(|v|serde_json::to_vec(v).is_ok_and(|b|b.len()<=262_144));
                if ledger.finish(&op,outcome,stored).is_err(){return Ok(error("receipt write failed after dispatch; inspect the editor"));}
                Ok(r.into())
            },
            _=>{
                let _ = ledger.finish(&op,Outcome::Unknown,None);
                Ok(error("editor outcome uncertain after dispatch; inspect document and premiere_receipt"))
            }
        }
    }
}

fn search_media(policy:&Policy,q:&str,limit:usize)->Value{
    let mut matches=Vec::new();let mut scanned=0usize;let mut truncated=false;
    let mut todo:Vec<_>=policy.roots().iter().cloned().map(|p|(p,0usize)).collect();
    while let Some((dir,depth))=todo.pop(){
        if scanned>=30_000||matches.len()>=limit{truncated=true;break;}
        let Ok(rd)=std::fs::read_dir(&dir)else{continue};
        for entry in rd.flatten(){
            scanned+=1;
            if scanned>30_000||matches.len()>=limit{truncated=true;break;}
            let Ok(kind)=entry.file_type()else{continue};
            if kind.is_symlink(){continue;}
            if kind.is_dir()&&depth<16{todo.push((entry.path(),depth+1));continue;}
            let name=entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_file()&&name.contains(q)
                && let Ok(p)=policy.existing_media(&entry.path()){
                    matches.push(json!({"path":p,"bytes":std::fs::metadata(entry.path()).map(|m|m.len()).ok()}));
                }
        }
    }
    json!({"matches":matches,"scanned":scanned,"truncated":truncated})
}

#[derive(Clone)]
pub struct GatewayConfig {pub port:u16,pub bearer:String}
#[derive(Clone)]
struct Auth {bearer:Arc<String>,host:String}
async fn authenticate(State(auth):State<Auth>,req:Request,next:Next)->Response{
    let expected=format!("Bearer {}",auth.bearer);
    let actual=req.headers().get("authorization").and_then(|v|v.to_str().ok()).unwrap_or("");
    if req.headers().contains_key("origin"){return StatusCode::FORBIDDEN.into_response();}
    if req.headers().get("host").and_then(|h|h.to_str().ok())!=Some(auth.host.as_str()){return StatusCode::FORBIDDEN.into_response();}
    if actual.len()!=expected.len()||actual.as_bytes().ct_eq(expected.as_bytes()).unwrap_u8()!=1{return StatusCode::UNAUTHORIZED.into_response();}
    next.run(req).await
}

pub fn router<H:ServerHandler+Clone>(handler:Gateway<H>,cfg:GatewayConfig,stop:CancellationToken)->Result<Router,String>{
    if cfg.port<1024||cfg.bearer.len()!=64||!cfg.bearer.bytes().all(|b|b.is_ascii_hexdigit()){return Err("gateway requires a 256-bit random hex bearer token and nonprivileged port".into());}
    let host=format!("127.0.0.1:{}",cfg.port);
    let service:StreamableHttpService<Gateway<H>,LocalSessionManager>=StreamableHttpService::new(
        move||Ok(handler.clone()),Default::default(),
        StreamableHttpServerConfig::default().with_legacy_session_mode(false).with_json_response(true)
        .with_allowed_hosts([host.clone()]).enforce_origin_validation().with_cancellation_token(stop),
    );
    let auth=Auth{bearer:Arc::new(cfg.bearer),host};
    Ok(Router::new().nest_service("/mcp",service).route("/health",get(||async{axum::Json(json!({"status":"ready","server":"Premiere","editor_connection":"check premiere_snapshot"}))}))
        .layer(RequestBodyLimitLayer::new(1_048_576))
        .layer(middleware::from_fn_with_state(auth,authenticate)))
}
pub async fn serve<H:ServerHandler+Clone>(handler:Gateway<H>,cfg:GatewayConfig,stop:CancellationToken)->Result<(),String>{
    serve_ready(handler,cfg,stop,||{}).await
}
pub async fn serve_ready<H:ServerHandler+Clone,F:FnOnce()>(handler:Gateway<H>,cfg:GatewayConfig,stop:CancellationToken,ready:F)->Result<(),String>{
    let listener=tokio::net::TcpListener::bind(("127.0.0.1",cfg.port)).await.map_err(|e|e.to_string())?;
    let app=router(handler,cfg,stop.child_token())?;
    ready();
    axum::serve(listener,app).with_graceful_shutdown(stop.cancelled_owned()).await.map_err(|e|e.to_string())
}
pub fn random_token()->Result<String,String>{
    let mut bytes=[0u8;32];getrandom::fill(&mut bytes).map_err(|_|"secure random source unavailable")?;
    Ok(bytes.iter().map(|b|format!("{b:02x}")).collect())
}
