use anyhow::Context;
use tracing::info;
use wm_common::{
  TilingDirection, TilingStrategy, WmEvent, WorkspaceConfig,
};

use super::sort_workspaces;
use crate::{
  commands::container::attach_container,
  models::{Monitor, Workspace, WorkspaceTarget},
  traits::{CommonGetters, PositionGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Activates a workspace on the target monitor.
///
/// If no workspace name is provided, the first suitable workspace defined
/// in the user's config will be used.
///
/// If no target monitor is provided, the workspace is activated on
/// whichever monitor it is bound to, or the currently focused monitor.
///
/// When `general.per_monitor_workspaces` is enabled, a workspace is only
/// considered active if it exists on the target monitor, and monitor
/// bindings are ignored.
///
/// Returns the newly activated `Workspace`.
pub fn activate_workspace(
  workspace_name: Option<&str>,
  target_monitor: Option<Monitor>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<Workspace> {
  let focused_monitor = || {
    state
      .focused_container()
      .and_then(|focused| focused.monitor())
  };

  // With per-monitor workspaces, the set of available workspace configs
  // depends on the target monitor, so it needs to be resolved up front.
  let target_monitor = if config.per_monitor_workspaces() {
    Some(
      target_monitor
        .or_else(focused_monitor)
        .context("Failed to get a target monitor for the workspace.")?,
    )
  } else {
    target_monitor
  };

  let active_workspaces = match &target_monitor {
    Some(monitor) if config.per_monitor_workspaces() => {
      monitor.workspaces()
    }
    _ => state.workspaces(),
  };

  let workspace_config = workspace_config(
    workspace_name,
    target_monitor.as_ref(),
    &active_workspaces,
    config,
  )?;

  let target_monitor = target_monitor
    .or_else(|| {
      workspace_config.bind_to_monitor.and_then(|index| {
        state
          .monitors()
          .into_iter()
          .find(|monitor| monitor.index() == index as usize)
      })
    })
    .or_else(focused_monitor)
    .context("Failed to get a target monitor for the workspace.")?;

  let monitor_rect = target_monitor.to_rect()?;

  let tiling_direction = if monitor_rect.height() > monitor_rect.width() {
    TilingDirection::Vertical
  } else {
    TilingDirection::Horizontal
  };

  let workspace = Workspace::new(
    workspace_config.clone(),
    config.value.gaps.clone(),
    tiling_direction,
    config.value.general.window_icons_enabled,
  );

  // Attach the created workspace to the specified monitor.
  attach_container(
    &workspace.clone().into(),
    &target_monitor.clone().into(),
    None,
    &TilingStrategy::Equal,
  )?;

  sort_workspaces(&target_monitor, config)?;

  info!("Activating workspace: {workspace}");

  state.emit_event(WmEvent::WorkspaceActivated {
    activated_workspace: workspace.to_dto()?,
  });

  Ok(workspace)
}

/// Resolves a `WorkspaceTarget` relative to `origin_workspace`,
/// activating the target workspace if it isn't already active.
///
/// Returns `None` if the target doesn't resolve to any workspace (e.g.
/// there is no recent workspace).
pub fn get_or_activate_workspace(
  origin_workspace: &Workspace,
  target: WorkspaceTarget,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<Option<Workspace>> {
  let target_match =
    state.workspace_by_target(origin_workspace, target, config)?;

  match (target_match.workspace, target_match.name) {
    (Some(workspace), _) => Ok(Some(workspace)),
    (None, Some(name)) => activate_workspace(
      Some(&name),
      target_match.activation_monitor,
      state,
      config,
    )
    .map(Some),
    (None, None) => Ok(None),
  }
}

/// Gets config for the workspace to activate.
///
/// `active_workspaces` is the set of workspaces whose configs are
/// considered unavailable.
fn workspace_config(
  workspace_name: Option<&str>,
  target_monitor: Option<&Monitor>,
  active_workspaces: &[Workspace],
  config: &UserConfig,
) -> anyhow::Result<WorkspaceConfig> {
  let found_config = match workspace_name {
    Some(workspace_name) => config
      .inactive_workspace_configs(active_workspaces)
      .into_iter()
      .find(|config| config.name == workspace_name)
      .with_context(|| {
        format!(
          "Workspace with name '{workspace_name}' doesn't exist or is already active."
        )
      }),
    None => target_monitor
      .and_then(|target_monitor| {
        config.workspace_config_for_monitor(
          target_monitor,
          active_workspaces,
        )
      })
      .or_else(|| config.next_inactive_workspace_config(active_workspaces))
      .context("No workspace config available to activate workspace."),
  };

  found_config.cloned()
}

#[cfg(test)]
mod tests {
  use super::activate_workspace;
  use crate::{
    models::{Monitor, Workspace},
    traits::CommonGetters,
    user_config::UserConfig,
    wm_state::WmState,
  };

  fn setup() -> (WmState, Monitor) {
    let left = Monitor::mock()
      .workspaces(vec![Workspace::mock().name("1".into()).call()])
      .call();
    let right = Monitor::mock()
      .workspaces(vec![Workspace::mock().name("2".into()).call()])
      .call();
    let state = WmState::mock().monitors(vec![left.clone(), right]).call();

    (state, left)
  }

  #[test]
  fn activates_name_active_on_other_monitor_when_per_monitor() {
    let (mut state, left) = setup();
    let config =
      UserConfig::mock_with().per_monitor_workspaces(true).call();

    let workspace = activate_workspace(
      Some("2"),
      Some(left.clone()),
      &mut state,
      &config,
    )
    .unwrap();

    assert_eq!(workspace.monitor().map(|m| m.id()), Some(left.id()));
    assert_eq!(state.workspaces().len(), 3);

    // Without a name, the first config inactive on the monitor is used.
    let workspace =
      activate_workspace(None, Some(left), &mut state, &config).unwrap();

    assert_eq!(workspace.config().name, "3");
  }

  #[test]
  fn rejects_name_active_on_other_monitor_by_default() {
    let (mut state, left) = setup();
    let config = UserConfig::mock_with().call();

    assert!(activate_workspace(
      Some("2"),
      Some(left),
      &mut state,
      &config
    )
    .is_err());
  }
}
