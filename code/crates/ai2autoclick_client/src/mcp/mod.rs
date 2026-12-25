// mod.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Local stdio MCP server for AI2AutoClick (`is_on`, `turn_on`, `turn_off`, `set_click_rate`).

use crate::build_info;
use owner_connection::{McpExecutor, OwnerAdapter};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, Implementation, InitializeRequestParams,
        InitializeResult, JsonObject, ListToolsResult, PaginatedRequestParams, ProtocolVersion,
        ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
};
use std::{borrow::Cow, io, sync::Arc};
use tokio::io::{AsyncRead, AsyncWrite};

pub mod owner_connection;
mod protocol;
pub mod tools;

enum Backend {
    Owner(Arc<OwnerAdapter>),
    InMemory(Arc<dyn McpExecutor>),
}

/// Official-SDK stdio MCP service backed either by the local Unix socket owner or an in-memory test executor.
#[derive(Clone)]
pub struct McpService {
    backend: Arc<Backend>,
    output_schema: Arc<JsonObject>,
}

impl McpService {
    /// Construct a service connected lazily to the local `AI2AutoClick.app` owner.
    pub fn new(adapter: OwnerAdapter, output_schema: JsonObject) -> Self {
        Self {
            backend: Arc::new(Backend::Owner(Arc::new(adapter))),
            output_schema: Arc::new(output_schema),
        }
    }

    /// Construct a service backed by an in-memory executor for zero-I/O unit Cucumber scenarios.
    pub fn with_executor(executor: Arc<dyn McpExecutor>, output_schema: JsonObject) -> Self {
        Self {
            backend: Arc::new(Backend::InMemory(executor)),
            output_schema: Arc::new(output_schema),
        }
    }

    /// Serve bounded newline-delimited JSON-RPC frames over any async reader/writer pair.
    pub async fn serve_io<R, W>(self, read: R, write: W) -> io::Result<()>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        protocol::serve(self, read, write).await
    }
}

impl ServerHandler for McpService {
    fn get_info(&self) -> ServerConfig {
        let mut info = Implementation::new("ai2autoclick-mcp", build_info::VERSION);
        info.title = Some("AI2AutoClick".into());
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE)
            .with_server_info(info)
            .with_instructions(
                "Control AI2AutoClick auto-clicking (is_on, turn_on, turn_off, set_click_rate).",
            )
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(ProtocolVersion::known_up_to(
            &ProtocolVersion::LATEST_WITH_INITIALIZE,
        ))
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        let supported = self.supported_protocol_versions();
        if !supported.contains(&request.protocol_version) {
            return Err(ErrorData::unsupported_protocol_version(
                request.protocol_version,
                &supported,
            ));
        }
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.is_some_and(|request| request.cursor.is_some()) {
            return Err(ErrorData::invalid_params(
                "AI2AutoClick has no tool cursor.",
                None,
            ));
        }
        Ok(ListToolsResult::with_all_items(tools::definitions(
            self.output_schema.clone(),
        )))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools::definitions(self.output_schema.clone())
            .into_iter()
            .find(|tool| tool.name == name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let control = tools::Control::parse(request.name.as_ref(), request.arguments.as_ref())?;
        let backend = self.backend.clone();
        let outcome = tokio::select! {
            result = async move {
                match backend.as_ref() {
                    Backend::Owner(adapter) => adapter.call(control).await,
                    Backend::InMemory(executor) => Ok(executor.execute(control)),
                }
            } => result?,
            () = context.ct.cancelled() => {
                return Err(ErrorData::new(
                    rmcp::model::ErrorCode(-32800),
                    "The MCP request was cancelled; admitted owner intent is unchanged.",
                    None,
                ));
            }
        };
        Ok(tools::result(outcome)?.into())
    }
}
// end mod.rs
