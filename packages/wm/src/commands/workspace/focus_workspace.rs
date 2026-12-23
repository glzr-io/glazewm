use anyhow::Context;
use tracing::info;

use super::get_or_activate_workspace;
use crate::{
  commands::{
    container::set_focused_descendant, workspace::deactivate_workspace,
  },
  models::WorkspaceTarget,
  traits::CommonGetters,
  user_config::UserConfig,
  wm_state::{RecentWorkspace, WmState},
};

/// Focuses a workspace by a given target.
///
/// This target can be a workspace name, the most recently focused
/// workspace, the next workspace, the previous workspace, or the workspace
/// in a given direction from the currently focused workspace.
///
/// The workspace will be activated if it isn't already active.
pub fn focus_workspace(
  target: WorkspaceTarget,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focused_workspace = state
    .focused_container()
    .and_then(|focused| focused.workspace())
    .context("No workspace is currently focused.")?;

  // Reference to the focused workspace for saving it as recent. The
  // monitor is retrieved up front, since the workspace might get
  // deactivated below.
  let recent_workspace = RecentWorkspace {
    name: focused_workspace.config().name,
    monitor_id: focused_workspace
      .monitor()
      .context("Workspace has no parent monitor.")?
      .id(),
  };

  // Retrieve or activate the target workspace.
  let target_workspace =
    get_or_activate_workspace(&focused_workspace, target, state, config)?;

  if let Some(target_workspace) = target_workspace {
    info!("Focusing workspace: {target_workspace}");

    // Get the currently displayed workspace on the same monitor that the
    // workspace to focus is on.
    let displayed_workspace = target_workspace
      .monitor()
      .and_then(|monitor| monitor.displayed_workspace())
      .context("No workspace is currently displayed.")?;

    // Set focus to whichever window last had focus in workspace. If the
    // workspace has no windows, then set focus to the workspace itself.
    let container_to_focus = target_workspace
      .descendant_focus_order()
      .next()
      .unwrap_or_else(|| target_workspace.clone().into());

    set_focused_descendant(&container_to_focus, None);
    state.pending_sync.queue_focus_change();

    // Display the workspace to switch focus to.
    state
      .pending_sync
      .queue_container_to_redraw(displayed_workspace)
      .queue_container_to_redraw(target_workspace);

    // Get empty workspace to destroy (if one is found). Cannot destroy
    // empty workspaces if they're the only workspace on the monitor.
    let workspace_to_destroy =
      state.workspaces().into_iter().find(|workspace| {
        !workspace.config().keep_alive
          && !workspace.has_children()
          && !workspace.is_displayed()
      });

    if let Some(workspace) = workspace_to_destroy {
      deactivate_workspace(workspace, state)?;
    }

    // Save the currently focused workspace as recent.
    state.recent_workspace = Some(recent_workspace);
    state.pending_sync.queue_cursor_jump();
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::focus_workspace;
  use crate::{
    commands::container::set_focused_descendant,
    models::{Monitor, Workspace, WorkspaceTarget},
    traits::CommonGetters,
    user_config::UserConfig,
    wm_state::WmState,
  };

  #[test]
  fn focus_by_name_stays_on_focused_monitor_when_per_monitor() {
    let left_1 = Workspace::mock().name("1".into()).call();
    let right_2 = Workspace::mock().name("2".into()).call();
    let left = Monitor::mock().workspaces(vec![left_1.clone()]).call();
    let right = Monitor::mock().workspaces(vec![right_2.clone()]).call();
    let mut state = WmState::mock()
      .monitors(vec![left.clone(), right.clone()])
      .call();
    let config =
      UserConfig::mock_with().per_monitor_workspaces(true).call();

    set_focused_descendant(&left_1.into(), None);

    focus_workspace(
      WorkspaceTarget::Name("2".into()),
      &mut state,
      &config,
    )
    .unwrap();

    let focused = state
      .focused_container()
      .and_then(|focused| focused.workspace())
      .unwrap();

    assert_eq!(focused.config().name, "2");
    assert_eq!(focused.monitor().map(|m| m.id()), Some(left.id()));
    assert_ne!(focused.id(), right_2.id());
    assert_eq!(right.workspaces().len(), 1);

    // Toggling back to the recent workspace stays on the same monitor.
    focus_workspace(WorkspaceTarget::Recent, &mut state, &config).unwrap();

    let focused = state
      .focused_container()
      .and_then(|focused| focused.workspace())
      .unwrap();

    assert_eq!(focused.config().name, "1");
    assert_eq!(focused.monitor().map(|m| m.id()), Some(left.id()));
  }
}
