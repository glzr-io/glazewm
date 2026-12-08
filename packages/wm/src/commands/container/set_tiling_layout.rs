use anyhow::Context;
use wm_common::{TilingDirection, TilingLayout, TilingLayoutArg, WmEvent};

use super::flatten_child_split_containers;
use crate::{
  models::{Container, DirectionContainer},
  traits::{CommonGetters, TilingDirectionGetters},
  wm_state::WmState,
};

/// Sets the layout and/or tiling direction of the given container's
/// direction container (its parent, for a tiling window).
///
/// With several arguments, applies the first one that doesn't describe
/// the current state, like the `layout` command of `AeroSpace`. Does
/// nothing if every argument already describes it.
pub fn set_tiling_layout(
  container: Container,
  state: &mut WmState,
  layouts: &[TilingLayoutArg],
) -> anyhow::Result<()> {
  let Some(direction_container) = target_direction_container(container)?
  else {
    return Ok(());
  };

  let Some(arg) = TilingLayoutArg::first_to_apply(
    layouts,
    &direction_container.tiling_layout(),
    &direction_container.tiling_direction(),
  ) else {
    return Ok(());
  };

  apply_tiling_layout(
    &direction_container,
    arg.layout(),
    arg.direction(),
    state,
  )
}

/// Toggles the layout of the given container's direction container
/// between tiles and accordion.
pub fn toggle_tiling_layout(
  container: Container,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let Some(direction_container) = target_direction_container(container)?
  else {
    return Ok(());
  };

  let new_layout = direction_container.tiling_layout().inverse();

  apply_tiling_layout(&direction_container, Some(new_layout), None, state)
}

/// Gets the direction container whose layout a command on the given
/// container changes.
///
/// Returns `None` for containers that aren't part of the tiling tree
/// (e.g. floating windows).
fn target_direction_container(
  container: Container,
) -> anyhow::Result<Option<DirectionContainer>> {
  let direction_container = match container {
    Container::TilingWindow(window) => Some(
      window
        .direction_container()
        .context("No direction container.")?,
    ),
    Container::Split(split) => Some(split.into()),
    Container::Workspace(workspace) => Some(workspace.into()),
    _ => None,
  };

  Ok(direction_container)
}

/// Applies a new layout and/or tiling direction to a direction container,
/// and queues its children to be redrawn.
fn apply_tiling_layout(
  direction_container: &DirectionContainer,
  layout: Option<TilingLayout>,
  direction: Option<TilingDirection>,
  state: &mut WmState,
) -> anyhow::Result<()> {
  if let Some(direction) = direction.filter(|direction| {
    *direction != direction_container.tiling_direction()
  }) {
    direction_container.set_tiling_direction(direction.clone());

    state.emit_event(WmEvent::TilingDirectionChanged {
      direction_container: direction_container.to_dto()?,
      new_tiling_direction: direction,
    });
  }

  if let Some(layout) =
    layout.filter(|layout| *layout != direction_container.tiling_layout())
  {
    direction_container.set_tiling_layout(layout.clone());

    state.emit_event(WmEvent::TilingLayoutChanged {
      direction_container: direction_container.to_dto()?,
      new_tiling_layout: layout,
    });
  }

  let workspace =
    direction_container.workspace().context("No workspace.")?;

  // The container might now arrange its children the same way as its
  // parent or a child split container does, which makes one of them
  // redundant. For example, switching V[1 H[2 3]] to horizontal results
  // in H[1 H[2 3]], which is flattened to H[1 2 3].
  let parent = direction_container.parent();
  flatten_child_split_containers(&direction_container.clone().into())?;

  if let Some(parent) = parent.filter(|_| {
    matches!(direction_container, DirectionContainer::Split(_))
  }) {
    flatten_child_split_containers(&parent)?;
  }

  // Reorder the workspace so that the focused child of an accordion is
  // stacked above its siblings.
  state
    .pending_sync
    .queue_containers_to_redraw(workspace.tiling_children())
    .queue_workspace_to_reorder(workspace);

  Ok(())
}

#[cfg(test)]
mod tests {
  use tokio::sync::mpsc;
  use wm_common::{TilingDirection, TilingLayout, TilingLayoutArg};
  use wm_platform::Dispatcher;

  use super::{set_tiling_layout, toggle_tiling_layout};
  use crate::{
    models::{Monitor, SplitContainer, TilingWindow, Workspace},
    traits::{CommonGetters, TilingDirectionGetters},
    wm_state::WmState,
  };

  /// Creates a state for running commands in tests.
  fn mock_state() -> WmState {
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let (exit_tx, _exit_rx) = mpsc::unbounded_channel();
    WmState::new(Dispatcher::mock(), event_tx, exit_tx)
  }

  /// Creates a horizontal workspace holding a window and a split
  /// container of two windows, i.e. H[0 split[1 2]].
  fn mock_nested(
    split_direction: TilingDirection,
    split_layout: TilingLayout,
  ) -> (Monitor, Workspace, SplitContainer, Vec<TilingWindow>) {
    let windows = (0..3)
      .map(|_| TilingWindow::mock().call())
      .collect::<Vec<_>>();

    let split = SplitContainer::mock()
      .tiling_direction(split_direction)
      .tiling_containers(vec![
        windows[1].clone().into(),
        windows[2].clone().into(),
      ])
      .call();

    split.set_tiling_layout(split_layout);

    let workspace = Workspace::mock()
      .tiling_containers(vec![
        windows[0].clone().into(),
        split.clone().into(),
      ])
      .call();

    let monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();

    (monitor, workspace, split, windows)
  }

  #[test]
  fn sets_layout_of_window_parent() {
    let (_monitor, workspace, split, windows) =
      mock_nested(TilingDirection::Vertical, TilingLayout::Tiles);

    set_tiling_layout(
      windows[1].clone().into(),
      &mut mock_state(),
      &[TilingLayoutArg::Accordion],
    )
    .unwrap();

    assert_eq!(split.tiling_layout(), TilingLayout::Accordion);
    assert_eq!(workspace.tiling_layout(), TilingLayout::Tiles);
  }

  #[test]
  fn flattens_split_that_matches_its_parent() {
    // V-tiles split switched to horizontal: H[0 H[1 2]] -> H[0 1 2].
    let (_monitor, workspace, _split, windows) =
      mock_nested(TilingDirection::Vertical, TilingLayout::Tiles);

    set_tiling_layout(
      windows[1].clone().into(),
      &mut mock_state(),
      &[TilingLayoutArg::Horizontal],
    )
    .unwrap();

    assert_eq!(workspace.children().len(), 3);
    assert!(workspace.children().iter().all(|child| !child.is_split()));
  }

  #[test]
  fn keeps_split_with_different_layout() {
    // H-accordion split inside H-tiles stays, since it arranges its
    // windows differently.
    let (_monitor, workspace, split, windows) =
      mock_nested(TilingDirection::Horizontal, TilingLayout::Tiles);

    set_tiling_layout(
      windows[1].clone().into(),
      &mut mock_state(),
      &[TilingLayoutArg::Accordion],
    )
    .unwrap();

    assert_eq!(workspace.children().len(), 2);
    assert_eq!(split.tiling_layout(), TilingLayout::Accordion);
  }

  #[test]
  fn toggling_accordion_split_back_to_tiles_flattens_it() {
    let (_monitor, workspace, _split, windows) =
      mock_nested(TilingDirection::Horizontal, TilingLayout::Accordion);

    toggle_tiling_layout(windows[1].clone().into(), &mut mock_state())
      .unwrap();

    assert_eq!(workspace.children().len(), 3);
    assert!(workspace.children().iter().all(|child| !child.is_split()));
  }
}
