use anyhow::Context;
use wm_common::WmEvent;
use wm_platform::Direction;

use super::{
  activate_workspace, deactivate_workspace, merge_workspace,
  sort_workspaces,
};
use crate::{
  commands::container::{
    move_container_within_tree, set_focused_descendant,
  },
  models::Workspace,
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Moves a workspace to the monitor in the given direction.
///
/// When `general.per_monitor_workspaces` is enabled and the target
/// monitor already has a workspace with the same name, the windows are
/// merged into that workspace instead.
pub fn move_workspace_in_direction(
  workspace: &Workspace,
  direction: &Direction,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let origin_monitor = workspace.monitor().context("No monitor.")?;
  let Some(target_monitor) =
    state.monitor_in_direction(&origin_monitor, direction)?
  else {
    return Ok(());
  };

  // Get currently displayed workspace on the target monitor.
  let displayed_workspace = target_monitor
    .displayed_workspace()
    .context("No displayed workspace.")?;

  let merge_target = if config.per_monitor_workspaces() {
    state.workspace_by_name_in_scope(
      &workspace.config().name,
      &target_monitor,
      config,
    )
  } else {
    None
  };

  let updated_workspace = if let Some(merge_target) = merge_target {
    let had_focus = workspace.has_focus(None);

    merge_workspace(workspace, &merge_target, state)?;

    // Keep focus on the moved windows (or the merged workspace itself if
    // the moved workspace was empty).
    if had_focus {
      let container_to_focus = merge_target
        .descendant_focus_order()
        .next()
        .unwrap_or_else(|| merge_target.clone().into());

      set_focused_descendant(&container_to_focus, None);
      state.pending_sync.queue_focus_change();
    }

    deactivate_workspace(workspace.clone(), state)?;
    merge_target
  } else {
    move_container_within_tree(
      &workspace.clone().into(),
      &target_monitor.clone().into(),
      target_monitor.child_count(),
      state,
    )?;

    let windows = workspace
      .descendants()
      .filter_map(|descendant| descendant.as_window_container().ok());

    for window in windows {
      window.set_has_pending_dpi_adjustment(true);

      window.set_floating_placement(
        window
          .floating_placement()
          .translate_to_center(&workspace.to_rect()?),
      );
    }

    state
      .pending_sync
      .queue_container_to_redraw(workspace.clone());

    workspace.clone()
  };

  state
    .pending_sync
    .queue_cursor_jump()
    .queue_container_to_redraw(displayed_workspace);

  match origin_monitor.child_count() {
    0 => {
      // Prevent origin monitor from having no workspaces.
      activate_workspace(None, Some(origin_monitor), state, config)?;
    }
    _ => {
      // Redraw the workspace on the origin monitor.
      state.pending_sync.queue_container_to_redraw(
        origin_monitor
          .displayed_workspace()
          .context("No displayed workspace.")?,
      );
    }
  }

  // Get empty workspace to destroy (if one is found). Cannot destroy
  // empty workspaces if they're the only workspace on the monitor.
  let workspace_to_destroy =
    target_monitor.workspaces().into_iter().find(|workspace| {
      !workspace.config().keep_alive
        && !workspace.has_children()
        && !workspace.is_displayed()
    });

  if let Some(workspace) = workspace_to_destroy {
    deactivate_workspace(workspace, state)?;
  }

  sort_workspaces(&target_monitor, config)?;

  state.emit_event(WmEvent::WorkspaceUpdated {
    updated_workspace: updated_workspace.to_dto()?,
  });

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_platform::{Direction, Rect};

  use super::move_workspace_in_direction;
  use crate::{
    commands::container::set_focused_descendant,
    models::{Monitor, TilingWindow, Workspace},
    test_utils::{MOCK_MONITOR_HEIGHT, MOCK_MONITOR_WIDTH},
    traits::CommonGetters,
    user_config::UserConfig,
    wm_state::WmState,
  };

  #[test]
  fn merges_into_same_name_workspace_when_per_monitor() {
    let moved_window = TilingWindow::mock().call();
    let left_1 = Workspace::mock()
      .name("1".into())
      .tiling_containers(vec![moved_window.clone().into()])
      .call();
    let right_1 = Workspace::mock()
      .name("1".into())
      .tiling_containers(vec![TilingWindow::mock().call().into()])
      .call();

    let right_rect = Rect::from_xy(
      MOCK_MONITOR_WIDTH,
      0,
      MOCK_MONITOR_WIDTH,
      MOCK_MONITOR_HEIGHT,
    );
    let left = Monitor::mock().workspaces(vec![left_1.clone()]).call();
    let right = Monitor::mock()
      .bounds(right_rect.clone())
      .working_area(right_rect)
      .workspaces(vec![right_1.clone()])
      .call();
    let mut state = WmState::mock()
      .monitors(vec![left.clone(), right.clone()])
      .call();
    let config =
      UserConfig::mock_with().per_monitor_workspaces(true).call();

    set_focused_descendant(&moved_window.clone().into(), None);

    move_workspace_in_direction(
      &left_1,
      &Direction::Right,
      &mut state,
      &config,
    )
    .unwrap();

    assert!(left_1.is_detached());
    assert_eq!(right.workspaces().len(), 1);
    assert_eq!(right_1.child_count(), 2);
    assert_eq!(
      moved_window.workspace().map(|w| w.id()),
      Some(right_1.id())
    );
    assert_eq!(
      state.focused_container().map(|c| c.id()),
      Some(moved_window.id())
    );

    // The left monitor gets a new workspace to avoid being empty.
    assert_eq!(left.workspaces().len(), 1);
    assert!(!left.workspaces()[0].has_children());
  }
}
