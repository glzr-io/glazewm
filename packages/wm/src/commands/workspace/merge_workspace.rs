use anyhow::Context;

use crate::{
  commands::container::{
    flatten_child_split_containers, move_container_within_tree,
  },
  models::{Container, WindowContainer, Workspace},
  traits::{CommonGetters, PositionGetters, WindowGetters},
  wm_state::WmState,
};

/// Moves all children of `source` into `target`, leaving `source` empty.
///
/// Used when `general.per_monitor_workspaces` is enabled and a workspace
/// needs to be placed on a monitor that already has a workspace with the
/// same name. The caller is responsible for deactivating `source`
/// afterwards.
pub fn merge_workspace(
  source: &Workspace,
  target: &Workspace,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let source_monitor = source.monitor().context("No monitor.")?;
  let target_monitor = target.monitor().context("No monitor.")?;
  let target_container: Container = target.clone().into();

  let is_cross_monitor = source_monitor.id() != target_monitor.id();
  let has_dpi_difference =
    source_monitor.has_dpi_difference(&target_container)?;

  let moved_windows = source
    .descendants()
    .filter_map(|descendant| descendant.as_window_container().ok())
    .collect::<Vec<WindowContainer>>();

  // Preserve the original order of the children by appending each one.
  for child in source.children() {
    move_container_within_tree(
      &child,
      &target_container,
      target.child_count(),
      state,
    )?;
  }

  // Moved split containers might share the target's tiling direction,
  // in which case they're redundant.
  flatten_child_split_containers(&target_container)?;

  for window in &moved_windows {
    if has_dpi_difference {
      window.set_has_pending_dpi_adjustment(true);
    }

    if is_cross_monitor {
      window.set_floating_placement(
        window
          .floating_placement()
          .translate_to_center(&target.to_rect()?),
      );
    }
  }

  state.pending_sync.queue_container_to_redraw(target.clone());

  Ok(())
}
