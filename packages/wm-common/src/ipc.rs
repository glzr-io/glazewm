use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{BindingModeConfig, ContainerDto, TilingDirection, WmEvent};

pub const DEFAULT_IPC_PORT: u32 = 6123;

/// Environment variable that overrides the port of the IPC server.
pub const IPC_PORT_ENV_VAR: &str = "GLAZEWM_IPC_PORT";

/// Gets the port of the IPC server.
///
/// Used by both the WM and its clients, so they agree on the port.
///
/// Returns the port in the `GLAZEWM_IPC_PORT` environment variable if it
/// holds a valid port, and `DEFAULT_IPC_PORT` otherwise.
///
/// Logs a warning if the variable is set but isn't a valid port.
#[must_use]
pub fn ipc_port() -> u32 {
  let Ok(value) = std::env::var(IPC_PORT_ENV_VAR) else {
    return DEFAULT_IPC_PORT;
  };

  parse_ipc_port(&value).unwrap_or_else(|| {
    tracing::warn!(
      "Ignoring invalid {IPC_PORT_ENV_VAR} value '{value}', using port {DEFAULT_IPC_PORT}."
    );
    DEFAULT_IPC_PORT
  })
}

/// Parses an IPC port.
///
/// Returns `None` if `value` isn't a valid non-zero port.
fn parse_ipc_port(value: &str) -> Option<u32> {
  value
    .trim()
    .parse::<u16>()
    .ok()
    .filter(|port| *port != 0)
    .map(u32::from)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "messageType", rename_all = "snake_case")]
pub enum ServerMessage {
  ClientResponse(ClientResponseMessage),
  EventSubscription(EventSubscriptionMessage),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientResponseMessage {
  pub client_message: String,
  pub data: Option<ClientResponseData>,
  pub error: Option<String>,
  pub success: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ClientResponseData {
  AppMetadata(AppMetadataData),
  BindingModes(BindingModesData),
  Command(CommandData),
  EventSubscribe(EventSubscribeData),
  EventUnsubscribe,
  Focused(FocusedData),
  Monitors(MonitorsData),
  TilingDirection(TilingDirectionData),
  Windows(WindowsData),
  Workspaces(WorkspacesData),
  Paused(bool),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMetadataData {
  pub version: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingModesData {
  pub binding_modes: Vec<BindingModeConfig>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandData {
  pub subject_container_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventSubscribeData {
  pub subscription_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusedData {
  pub focused: ContainerDto,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorsData {
  pub monitors: Vec<ContainerDto>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TilingDirectionData {
  pub tiling_direction: TilingDirection,
  pub direction_container: ContainerDto,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsData {
  pub windows: Vec<ContainerDto>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacesData {
  pub workspaces: Vec<ContainerDto>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventSubscriptionMessage {
  pub data: Option<WmEvent>,
  pub error: Option<String>,
  pub subscription_id: Uuid,
  pub success: bool,
}

#[cfg(test)]
mod tests {
  use super::parse_ipc_port;

  #[test]
  fn parses_valid_port() {
    assert_eq!(parse_ipc_port("6124"), Some(6124));
    assert_eq!(parse_ipc_port(" 7000 "), Some(7000));
  }

  #[test]
  fn rejects_invalid_port() {
    for value in ["", "abc", "0", "70000", "-1"] {
      assert_eq!(parse_ipc_port(value), None, "{value:?}");
    }
  }
}
