// owner_connection.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Lazy same-session owner connector for `ai2autoclick-mcp`.

use super::tools::Control;
use crate::{
    contract::{
        ClickRateUpdate, Clicking, ControlResult, Fault, OwnerLocation, StartClickingRequest,
        StartSource, StopClickingRequest, StopSource,
    },
    ipc::{OwnerConnection, for_current_user},
};
use ai2autoclick_native::launch::{BundleLauncher, OwnerLauncher};
use rmcp::ErrorData;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Mutex as AsyncMutex;

/// Execution boundary invoked by `McpService` for each validated tool call.
pub trait McpExecutor: Send + Sync {
    /// Execute one validated MCP tool control and return its `ControlResult`.
    fn execute(&self, control: Control) -> ControlResult;
}

enum Configuration {
    Bundled,
    Explicit(OwnerLocation, Arc<dyn OwnerLauncher>),
}

/// Lazy same-session owner connector; discovery (`is_on`) never launches an offline owner.
pub struct OwnerAdapter {
    configuration: Configuration,
    connector: AsyncMutex<Option<Arc<OwnerConnection>>>,
}

impl OwnerAdapter {
    /// Resolve the containing `AI2AutoClick.app` bundle and login session on first control.
    pub fn bundled() -> Self {
        Self {
            configuration: Configuration::Bundled,
            connector: AsyncMutex::new(None),
        }
    }

    /// Inject an explicit test owner location and launcher for E2E socket scenarios.
    pub fn for_owner(location: OwnerLocation, launcher: Arc<dyn OwnerLauncher>) -> Self {
        Self {
            configuration: Configuration::Explicit(location, launcher),
            connector: AsyncMutex::new(None),
        }
    }

    async fn connector(&self) -> Result<Arc<OwnerConnection>, Fault> {
        let mut guard = self.connector.lock().await;
        if let Some(existing) = &*guard {
            return Ok(existing.clone());
        }
        let (location, launcher): (_, Arc<dyn OwnerLauncher>) = match &self.configuration {
            Configuration::Bundled => {
                let executable = std::env::current_exe().map_err(|_| unavailable())?;
                let bundle = containing_bundle(executable)?;
                let directory = ai2autoclick_native::identity::runtime_directory()?;
                (
                    for_current_user(directory),
                    Arc::new(BundleLauncher::new(bundle)),
                )
            }
            Configuration::Explicit(location, launcher) => (location.clone(), launcher.clone()),
        };
        let connection = Arc::new(OwnerConnection::new(location, launcher).map_err(|_| {
            Fault::new(
                "owner_connection_failed",
                "The owner connector could not start.",
                true,
            )
        })?);
        *guard = Some(connection.clone());
        Ok(connection)
    }

    /// Dispatch a validated MCP control to the local owner over Unix sockets.
    pub async fn call(&self, control: Control) -> Result<ControlResult, ErrorData> {
        let connection = match self.connector().await {
            Ok(connection) => connection,
            Err(fault) => {
                return Ok(ControlResult {
                    status: None,
                    error: Some(fault),
                });
            }
        };
        let outcome = tokio::task::spawn_blocking(move || match control {
            Control::IsOn => connection.query_without_launch(),
            Control::TurnOn {
                clicks_per_sec_tenths,
            } => connection.send_control::<Clicking::Session::Start::Begin>(StartClickingRequest {
                source: StartSource::Mcp,
                clicks_per_sec_tenths,
            }),
            Control::TurnOff => {
                connection.send_control::<Clicking::Session::Stop::Begin>(StopClickingRequest {
                    source: StopSource::Mcp,
                })
            }
            Control::SetClickRate {
                clicks_per_sec_tenths,
            } => connection.send_control::<Clicking::Rate::Set::Begin>(ClickRateUpdate::Tenths {
                clicks_per_sec_tenths,
                clamp: false,
            }),
        })
        .await
        .map_err(|_| ErrorData::internal_error("Owner control worker panicked.", None))?;
        Ok(outcome)
    }
}

fn unavailable() -> Fault {
    Fault::new(
        "owner_bundle_unavailable",
        "Run the MCP executable from its AI2AutoClick.app bundle.",
        true,
    )
}

fn containing_bundle(executable: PathBuf) -> Result<PathBuf, Fault> {
    let executable = executable.canonicalize().map_err(|_| unavailable())?;
    let macos = executable.parent().ok_or_else(unavailable)?;
    let contents = macos.parent().ok_or_else(unavailable)?;
    let bundle = contents.parent().ok_or_else(unavailable)?;
    if executable
        .file_name()
        .is_none_or(|name| name != "ai2autoclick-mcp")
        || macos.file_name().is_none_or(|name| name != "MacOS")
        || contents.file_name().is_none_or(|name| name != "Contents")
        || bundle
            .extension()
            .is_none_or(|extension| extension != "app")
    {
        return Err(unavailable());
    }
    Ok(bundle.to_path_buf())
}
// end owner_connection.rs
