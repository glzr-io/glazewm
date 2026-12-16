use anyhow::Context;
use tracing::info;
use wm_common::{TilingStrategy, WmEvent};

use crate::{
  commands::{
    container::{detach_container, move_container_within_tree},
    workspace::{deactivate_workspace, merge_workspace, sort_workspaces},
  },
  models::Monitor,
  traits::CommonGetters,
  user_config::UserConfig,
  wm_state::WmState,
};

#[allow(clippy::needless_pass_by_value)]
pub fn remove_monitor(
  monitor: Monitor,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  info!("Removing monitor: {monitor}");

  let target_monitor = state
    .monitors()
    .into_iter()
    .find(|m| m.id() != monitor.id())
    .context("No target monitor to move workspaces.")?;

  // Avoid moving empty workspaces.
  let workspaces_to_move =
    monitor.workspaces().into_iter().filter(|workspace| {
      workspace.has_children() || workspace.config().keep_alive
    });

  for workspace in workspaces_to_move {
    // With per-monitor workspaces, the target monitor might already have
    // a workspace with the same name. If so, merge the windows into it.
    let merge_target = if config.per_monitor_workspaces() {
      state.workspace_by_name_in_scope(
        &workspace.config().name,
        &target_monitor,
        config,
      )
    } else {
      None
    };

    if let Some(merge_target) = merge_target {
      merge_workspace(&workspace, &merge_target, state)?;
      deactivate_workspace(workspace, state)?;

      state.emit_event(WmEvent::WorkspaceUpdated {
        updated_workspace: merge_target.to_dto()?,
      });

      continue;
    }

    // Move workspace to target monitor.
    move_container_within_tree(
      &workspace.clone().into(),
      &target_monitor.clone().into(),
      target_monitor.child_count(),
      state,
    )?;

    sort_workspaces(&target_monitor, config)?;

    state.emit_event(WmEvent::WorkspaceUpdated {
      updated_workspace: workspace.to_dto()?,
    });
  }

  detach_container(monitor.clone().into(), &TilingStrategy::Equal)?;

  state.emit_event(WmEvent::MonitorRemoved {
    removed_id: monitor.id(),
    removed_device_name: monitor.native_properties().device_name,
  });

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::remove_monitor;
  use crate::{
    models::{Monitor, TilingWindow, Workspace},
    traits::CommonGetters,
    user_config::UserConfig,
    wm_state::WmState,
  };

  #[test]
  fn merges_into_same_name_workspace_when_per_monitor() {
    let moved_window = TilingWindow::mock().call();
    let removed_1 = Workspace::mock()
      .name("1".into())
      .tiling_containers(vec![moved_window.clone().into()])
      .call();
    let remaining_1 = Workspace::mock()
      .name("1".into())
      .tiling_containers(vec![TilingWindow::mock().call().into()])
      .call();

    let removed =
      Monitor::mock().workspaces(vec![removed_1.clone()]).call();
    let remaining =
      Monitor::mock().workspaces(vec![remaining_1.clone()]).call();
    let mut state = WmState::mock()
      .monitors(vec![removed.clone(), remaining.clone()])
      .call();
    let config =
      UserConfig::mock_with().per_monitor_workspaces(true).call();

    remove_monitor(removed, &mut state, &config).unwrap();

    assert_eq!(state.monitors().len(), 1);
    assert_eq!(remaining.workspaces().len(), 1);
    assert_eq!(remaining_1.child_count(), 2);
    assert_eq!(
      moved_window.workspace().map(|w| w.id()),
      Some(remaining_1.id())
    );
  }
}
