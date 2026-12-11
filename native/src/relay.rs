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
            .map_err(|_|ErrorData::internal_error("Open ApertureCut first, or refresh tools if the local MCP token was rotated",None))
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
        // The busy connection serializes data-plane requests. Cancellation must
        // reach the gateway while the operation still owns that connection.
        if p.name == "premiere_cancel" {
            let connection = self.connect().await?;
            return connection.call_tool_once(p).await.map_err(|_| {
                ErrorData::internal_error("cancel delivery uncertain; inspect the operation receipt", None)
            });
        }
        let mut lock=self.connection.lock().await;
        if lock.as_ref().is_none_or(|c|c.is_closed()){*lock=Some(self.connect().await?);}
        let op=p.arguments.as_ref().and_then(|a|a.get("operation_id")).and_then(serde_json::Value::as_str).map(str::to_owned);
        let connection=lock.as_ref().ok_or_else(||ErrorData::internal_error("no local connection",None))?;
        let reply=tokio::select!{
            r=connection.call_tool_once(p)=>r,
            _=ctx.ct.cancelled()=>{
                // rmcp 3.6 call_tool_once cancels on drop. Reset the cached connection
                // and explicitly signal the gateway by operation ID on a separate connection.
                *lock=None;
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
fn interpret_helper_token_output(code:Option<i32>,success:bool,stdout:&[u8])->Result<String,&'static str>{
    if !success{
        return match code{
            Some(2)=>Err("Open ApertureCut (or ApertureCut MCP Setup) and enable local Premiere MCP first"),
            _=>Err("Local MCP configuration in ~/Library/Application Support/ApertureCut/mcp-settings.json is invalid; quit ApertureCut and run ApertureCut MCP Setup"),
        };
    }
    let raw=std::str::from_utf8(stdout).map_err(|_|"invalid local credential")?;
    let trimmed=raw.trim();
    if trimmed.len()!=64||!trimmed.bytes().all(|b|b.is_ascii_hexdigit()){
        return Err("invalid local credential");
    }
    Ok(trimmed.to_owned())
}
pub async fn run()->Result<(),String>{
    let helper=config_helper()?;
    let result=std::process::Command::new(helper).arg("--local-token").output().map_err(|_|"native MCP configuration helper unavailable")?;
    let token=interpret_helper_token_output(result.status.code(),result.status.success(),&result.stdout)?;
    let relay=Relay::new(token,19790)?;
    relay.serve(stdio()).await.map_err(|_|"MCP initialization failed")?.waiting().await.map_err(|_|"MCP relay stopped unexpectedly")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_token_output_distinguishes_missing_invalid_and_valid_tokens() {
        let missing = interpret_helper_token_output(Some(2), false, b"").unwrap_err();
        assert!(missing.contains("enable local Premiere MCP first"), "{missing}");
        assert!(!missing.contains("Keychain"), "{missing}");

        let corrupt = interpret_helper_token_output(Some(1), false, b"").unwrap_err();
        assert!(corrupt.contains("mcp-settings.json"), "{corrupt}");
        assert!(corrupt.contains("ApertureCut MCP Setup"), "{corrupt}");

        let signaled = interpret_helper_token_output(None, false, b"").unwrap_err();
        assert!(signaled.contains("mcp-settings.json"), "{signaled}");

        let malformed = interpret_helper_token_output(Some(0), true, b"not-a-64-char-hex-token\n").unwrap_err();
        assert_eq!(malformed, "invalid local credential");

        let valid_hex = format!("{}\n", "0123456789abcdef".repeat(4));
        let ok = interpret_helper_token_output(Some(0), true, valid_hex.as_bytes()).unwrap();
        assert_eq!(ok.len(), 64);
    }

    #[tokio::test]
    async fn cancelled_tool_call_clears_cached_data_connection_and_recovers() {
        use crate::{Access, Gateway, GatewayConfig, Policy};
        use rmcp::model::{CallToolResult, ContentBlock as Content};
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let token = "b".repeat(64);
        let entered = Arc::new(tokio::sync::Notify::new());
        #[derive(Clone)]
        struct SlowEditor {
            entered: Arc<tokio::sync::Notify>,
        }
        impl ServerHandler for SlowEditor {
            async fn call_tool(
                &self,
                p: CallToolRequestParams,
                ctx: RequestContext<RoleServer>,
            ) -> Result<CallToolResponse, ErrorData> {
                if p.name == "doc_inspect" && p.arguments.as_ref().and_then(|a| a.get("slow")).is_some() {
                    self.entered.notify_one();
                    ctx.ct.cancelled().await;
                    return Ok(CallToolResult::error(vec![Content::text("cancelled")]).into());
                }
                Ok(CallToolResult::success(vec![Content::text("{\"project\":{\"id\":1}}")]).into())
            }
        }
        let app = crate::gateway::router(
            Gateway::new(
                SlowEditor { entered: entered.clone() },
                Policy::new(Access::Inspect, vec![]).unwrap(),
            ),
            GatewayConfig { port, bearer: token.clone() },
            tokio_util::sync::CancellationToken::new(),
        )
        .unwrap();
        let http = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let relay = Relay::new(token, port).unwrap();
        let relay_handle = relay.clone();
        let (client_io, server_io) = tokio::io::duplex(8192);
        let server = tokio::spawn(async move { relay_handle.serve(server_io).await.unwrap().waiting().await });
        let client = ().serve(client_io).await.unwrap();

        let slow_args = serde_json::json!({"slow": true}).as_object().unwrap().clone();
        let mut slow_call = Box::pin(
            client.call_tool_once(CallToolRequestParams::new("doc_inspect").with_arguments(slow_args)),
        );
        tokio::select! {
            _ = &mut slow_call => panic!("slow call returned before cancellation"),
            _ = entered.notified() => {}
        }
        drop(slow_call);

        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if relay.connection.lock().await.is_none() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("cancelled call should clear cached data connection");

        let fast = tokio::time::timeout(
            Duration::from_secs(5),
            client.call_tool_once(CallToolRequestParams::new("doc_inspect")),
        )
        .await
        .unwrap()
        .unwrap();
        let CallToolResponse::Complete(fast_res) = fast else {
            panic!("missing recovery response");
        };
        assert_ne!(fast_res.is_error, Some(true));

        drop(client);
        server.abort();
        http.abort();
    }

    #[tokio::test]
    async fn explicit_cancel_reaches_gateway_while_data_connection_is_busy() {
        use crate::{Access, Gateway, GatewayConfig, Policy};
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let token = "a".repeat(64);
        #[derive(Clone)]
        struct Editor;
        impl ServerHandler for Editor {}
        let app = crate::gateway::router(
            Gateway::new(Editor, Policy::new(Access::Full, vec![]).unwrap()),
            GatewayConfig { port, bearer: token.clone() },
            tokio_util::sync::CancellationToken::new(),
        ).unwrap();
        let http = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let relay = Relay::new(token, port).unwrap();
        let busy = relay.connection.clone().lock_owned().await;
        let (client_io, server_io) = tokio::io::duplex(8192);
        let server = tokio::spawn(async move { relay.serve(server_io).await.unwrap().waiting().await });
        let client = ().serve(client_io).await.unwrap();
        let args = serde_json::json!({"operation_id":"cancel-test"}).as_object().unwrap().clone();
        let reply = tokio::time::timeout(Duration::from_secs(5),
            client.call_tool_once(CallToolRequestParams::new("premiere_cancel").with_arguments(args)))
            .await.unwrap().unwrap();
        let CallToolResponse::Complete(reply) = reply else { panic!("missing response") };
        let wire = serde_json::to_string(&reply).unwrap();
        assert!(wire.contains("signal_sent") && wire.contains("false"), "{wire}");
        drop(busy);
        drop(client);
        server.abort();
        http.abort();
    }
}
