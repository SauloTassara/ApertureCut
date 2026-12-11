//! Native local MCP relay: Codex (stdio) -> ApertureCut (loopback HTTP).
//! Never launches the editor, never creates a headless editing session.
use rmcp::{ServerHandler,ServiceExt,ErrorData,RoleServer,RoleClient,model::{CallToolRequestParams,CallToolResponse,Implementation,ListToolsResult,PaginatedRequestParams,ServerConfig,ServerCapabilities},service::{RequestContext,RunningService},transport::{stdio,streamable_http_client::{StreamableHttpClientTransport,StreamableHttpClientTransportConfig}}};
use std::{sync::Arc,time::Duration,path::PathBuf};
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct Relay {token:String,port:u16,connection:Arc<Mutex<Option<RunningService<RoleClient,()>>>>}
impl Relay{
    pub fn new(token:String,port:u16)->Result<Self,String>{
        if token.len()!=64||!token.bytes().all(|b|b.is_ascii_hexdigit())||port<1024{return Err("invalid local gateway configuration".into());}
        Ok(Self{token,port,connection:Arc::new(Mutex::new(None))})
    }
    async fn connect(&self)->Result<RunningService<RoleClient,()>,ErrorData>{
        let client=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2)).timeout(Duration::from_secs(615)).build()
            .map_err(|_|ErrorData::internal_error("local HTTP client unavailable",None))?;
        let mut cfg=StreamableHttpClientTransportConfig::with_uri(format!("http://127.0.0.1:{}/mcp",self.port)).auth_header(self.token.clone()).max_concurrent_requests(1);
        cfg.reinit_on_expired_session=false;
        let transport=StreamableHttpClientTransport::with_client(client,cfg);
        tokio::time::timeout(Duration::from_secs(5),().serve(transport)).await
            .map_err(|_|ErrorData::internal_error("Open ApertureCut first; the local gateway is unavailable",None))?
            .map_err(|_|ErrorData::internal_error("Open ApertureCut first, or check the local MCP configuration",None))
    }
}
impl ServerHandler for Relay{
    fn get_info(&self)->ServerConfig{
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("Premiere","0.1.0"))
            .with_instructions("Local relay to the open ApertureCut editor. It does not start an editor or a headless session. After an uncertain edit, check premiere_receipt and the document before retrying.")
    }
    async fn list_tools(&self,p:Option<PaginatedRequestParams>,_:RequestContext<RoleServer>)->Result<ListToolsResult,ErrorData>{
        let mut lock=self.connection.lock().await;
        if lock.as_ref().is_none_or(|c|c.is_closed()){*lock=Some(self.connect().await?);}
        let reply=lock.as_ref().ok_or_else(||ErrorData::internal_error("no local connection",None))?.list_tools(p).await;
        match reply{Ok(r)=>Ok(r),Err(_)=>{*lock=None;Err(ErrorData::internal_error("local gateway disconnected; open the editor and retry discovery",None))}}
    }
    async fn call_tool(&self,p:CallToolRequestParams,ctx:RequestContext<RoleServer>)->Result<CallToolResponse,ErrorData>{
        let mut lock=self.connection.lock().await;
        if lock.as_ref().is_none_or(|c|c.is_closed()){*lock=Some(self.connect().await?);}
        let op=p.arguments.as_ref().and_then(|a|a.get("operation_id")).and_then(serde_json::Value::as_str).map(str::to_owned);
        let connection=lock.as_ref().ok_or_else(||ErrorData::internal_error("no local connection",None))?;
        let reply=tokio::select!{
            r=connection.call_tool_once(p)=>r,
            _=ctx.ct.cancelled()=>{
                // rmcp 3.6 call_tool_once cancels on drop. In addition, explicitly
                // signal the gateway by operation ID on a separate connection.
                if let Some(op)=op{
                    let relay=self.clone();
                    tokio::spawn(async move{
                        let _=tokio::time::timeout(Duration::from_secs(15),async move{
                            if let Ok(c)=relay.connect().await{
                                let mut args=serde_json::Map::new();
                                args.insert("operation_id".into(),serde_json::Value::String(op));
                                let _=c.call_tool_once(CallToolRequestParams::new("premiere_cancel").with_arguments(args)).await;
                            }
                        }).await;
                    });
                }
                return Err(ErrorData::internal_error("cancel requested; check operation receipt",None));
            }
        };
        match reply{
            Ok(r)=>Ok(r),
            Err(_)=>{*lock=None;Err(ErrorData::internal_error("local gateway disconnected; do not automatically replay an edit",None))}
        }
    }
}
fn config_helper()->Result<PathBuf,String>{
    let exe=std::env::current_exe().map_err(|_|"cannot locate relay")?;
    Ok(exe.parent().ok_or("relay has no containing directory")?.join("aperture-config"))
}
pub async fn run()->Result<(),String>{
    let helper=config_helper()?;
    let result=std::process::Command::new(helper).arg("--local-token").output().map_err(|_|"native Keychain helper unavailable")?;
    if !result.status.success(){return Err("Open ApertureCut and configure the local MCP first".into());}
    let token=String::from_utf8(result.stdout).map_err(|_|"invalid local credential")?;
    let relay=Relay::new(token.trim().to_owned(),19790)?;
    relay.serve(stdio()).await.map_err(|_|"MCP initialization failed")?.waiting().await.map_err(|_|"MCP relay stopped unexpectedly")?;
    Ok(())
}
