use tracing::info;
use wm_common::{ScratchpadWorkspaceSwitch, WindowState};

use crate::{
  commands::{
    container::move_container_within_tree, workspace::deactivate_workspace,
  },
  models::NonTilingWindow,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Moves windows that follow workspace switches to the workspace their
/// monitor now displays.
///
/// Floating windows that are sticky, and shown scratchpads with
/// `on_workspace_switch: follow`, stay on screen when their monitor
/// switches to another workspace. They keep their position and don't
/// take focus from the workspace's windows. On an empty workspace, the
/// window that moved along is its only window, so it gets focus.
///
/// Called after each event and command, before the platform sync, so
/// that they are never hidden along with the workspace they were on.
pub fn follow_workspace_switches(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let windows = state
    .windows()
    .into_iter()
    .filter_map(|window| window.as_non_tiling_window().cloned())
    .filter(|window| {
      matches!(window.state(), WindowState::Floating(_))
        && !hides_on_focus_loss(window, state, config)
        && (window.is_sticky()
          || follows_as_scratchpad(window, state, config))
    })
    .collect::<Vec<_>>();

  for window in windows {
    let Some(workspace) = window.workspace() else {
      continue;
    };

    if workspace.is_displayed() {
      continue;
    }

    let Some(target_workspace) = workspace
      .monitor()
      .and_then(|monitor| monitor.displayed_workspace())
    else {
      continue;
    };

    info!(
      "Moving window along to workspace {}: {}",
      target_workspace.config().name,
      window.as_window_container()?
    );

    move_container_within_tree(
      &window.clone().into(),
      &target_workspace.clone().into(),
      target_workspace.child_count(),
      state,
    )?;

    state
      .pending_sync
      .queue_container_to_redraw(window)
      .queue_workspace_to_reorder(target_workspace);

    // The workspace switch kept the previous workspace alive while the
    // window was still on it.
    if !workspace.config().keep_alive
      && !workspace.has_children()
      && !workspace.is_displayed()
    {
      deactivate_workspace(workspace, state)?;
    }
  }

  Ok(())
}

/// Whether the window is a shown scratchpad that follows workspace
/// switches.
fn follows_as_scratchpad(
  window: &NonTilingWindow,
  state: &WmState,
  config: &UserConfig,
) -> bool {
  state
    .scratchpads
    .by_window_id(window.id())
    .and_then(|entry| entry.name.as_deref())
    .and_then(|name| config.scratchpad_config(name))
    .is_some_and(|scratchpad| {
      scratchpad.on_workspace_switch == ScratchpadWorkspaceSwitch::Follow
    })
}

/// Whether the window is a shown scratchpad with `hide_on_focus_loss`.
///
/// Those never follow workspace switches, even when sticky: switching
/// workspace moves focus away from them, so they're hidden instead (by
/// `hide_unfocused_scratchpads`). Moving one along first would make it
/// the focused window of an empty workspace, and keep it shown.
fn hides_on_focus_loss(
  window: &NonTilingWindow,
  state: &WmState,
  config: &UserConfig,
) -> bool {
  state
    .scratchpads
    .by_window_id(window.id())
    .and_then(|entry| entry.name.as_deref())
    .and_then(|name| config.scratchpad_config(name))
    .is_some_and(|scratchpad| scratchpad.hide_on_focus_loss)
}
