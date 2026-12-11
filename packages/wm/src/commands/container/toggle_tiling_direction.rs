use anyhow::Context;
use wm_common::{GapsConfig, TilingDirection, TilingLayout, WmEvent};

use super::{flatten_split_container, wrap_in_split_container};
use crate::{
  models::{Container, DirectionContainer, SplitContainer, TilingWindow},
  traits::{CommonGetters, TilingDirectionGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Toggles the tiling direction of a tiling window or workspace.
///
/// For a window in an accordion, the accordion itself is flipped.
pub fn toggle_tiling_direction(
  container: Container,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let direction_container = match container {
    Container::TilingWindow(tiling_window) => {
      toggle_window_direction(tiling_window, state, &config.value.gaps)
    }
    Container::Workspace(workspace) => {
      workspace
        .set_tiling_direction(workspace.tiling_direction().inverse());

      Ok(workspace.into())
    }
    // Can only toggle tiling direction from a tiling window or workspace.
    _ => return Ok(()),
  }?;

  state.emit_event(WmEvent::TilingDirectionChanged {
    direction_container: direction_container.to_dto()?,
    new_tiling_direction: direction_container.tiling_direction(),
  });

  Ok(())
}

/// Toggles the tiling direction of a tiling window.
///
/// Returns the direction container whose tiling direction changed.
fn toggle_window_direction(
  tiling_window: TilingWindow,
  state: &mut WmState,
  gaps_config: &GapsConfig,
) -> anyhow::Result<DirectionContainer> {
  let parent = tiling_window
    .direction_container()
    .context("No direction container.")?;

  // In an accordion, flip the accordion itself. Wrapping the window in a
  // new split container would have no visible effect, since the split
  // would fill the accordion like any other window.
  if parent.tiling_layout() == TilingLayout::Accordion {
    parent.set_tiling_direction(parent.tiling_direction().inverse());
    state
      .pending_sync
      .queue_containers_to_redraw(parent.tiling_children());

    return Ok(parent);
  }

  // If the window is an only child, then either change the tiling
  // direction of its parent workspace or flatten its parent split
  // container.
  if tiling_window.tiling_siblings().count() == 0 {
    return match parent {
      DirectionContainer::Workspace(workspace) => {
        workspace
          .set_tiling_direction(workspace.tiling_direction().inverse());

        Ok(workspace.into())
      }
      DirectionContainer::Split(split_container) => {
        flatten_split_container(split_container.clone())?;

        tiling_window
          .direction_container()
          .context("No direction container.")
      }
    };
  }

  // Create a new split container to wrap the window.
  let split_container = SplitContainer::new(
    parent.tiling_direction().inverse(),
    gaps_config.clone(),
  );

  wrap_in_split_container(
    &split_container,
    &parent.into(),
    &[tiling_window.into()],
  )?;

  Ok(split_container.into())
}

pub fn set_tiling_direction(
  container: Container,
  state: &mut WmState,
  config: &UserConfig,
  tiling_direction: &TilingDirection,
) -> anyhow::Result<()> {
  let direction_container = container
    .direction_container()
    .context("No direction container.")?;

  if direction_container.tiling_direction() == *tiling_direction {
    Ok(())
  } else {
    toggle_tiling_direction(container, state, config)
  }
}

#[cfg(test)]
mod tests {
  use tokio::sync::mpsc;
  use wm_common::{GapsConfig, TilingDirection, TilingLayout};
  use wm_platform::Dispatcher;

  use super::toggle_window_direction;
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

  /// Creates a horizontal workspace of three windows with the given
  /// layout.
  fn mock_workspace(
    layout: TilingLayout,
  ) -> (Monitor, Workspace, Vec<TilingWindow>) {
    let windows = (0..3)
      .map(|_| TilingWindow::mock().call())
      .collect::<Vec<_>>();

    let workspace = Workspace::mock()
      .tiling_containers(windows.iter().cloned().map(Into::into).collect())
      .call();

    workspace.set_tiling_layout(layout);

    let monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();

    (monitor, workspace, windows)
  }

  #[test]
  fn flips_accordion_instead_of_wrapping_window() {
    let (_monitor, workspace, windows) =
      mock_workspace(TilingLayout::Accordion);

    let changed = toggle_window_direction(
      windows[1].clone(),
      &mut mock_state(),
      &GapsConfig::default(),
    )
    .unwrap();

    assert_eq!(changed.id(), workspace.id());
    assert_eq!(workspace.tiling_direction(), TilingDirection::Vertical);
    assert_eq!(workspace.tiling_layout(), TilingLayout::Accordion);
    assert_eq!(workspace.children().len(), 3);
    assert!(workspace.children().iter().all(|child| !child.is_split()));
  }

  #[test]
  fn flips_accordion_split_back() {
    let windows = (0..2)
      .map(|_| TilingWindow::mock().call())
      .collect::<Vec<_>>();

    let split = SplitContainer::mock()
      .tiling_direction(TilingDirection::Vertical)
      .tiling_containers(windows.iter().cloned().map(Into::into).collect())
      .call();

    split.set_tiling_layout(TilingLayout::Accordion);

    let workspace = Workspace::mock()
      .tiling_containers(vec![
        TilingWindow::mock().call().into(),
        split.clone().into(),
      ])
      .call();

    let _monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();

    let mut state = mock_state();
    let gaps = GapsConfig::default();

    toggle_window_direction(windows[0].clone(), &mut state, &gaps)
      .unwrap();
    assert_eq!(split.tiling_direction(), TilingDirection::Horizontal);

    toggle_window_direction(windows[0].clone(), &mut state, &gaps)
      .unwrap();
    assert_eq!(split.tiling_direction(), TilingDirection::Vertical);
    assert_eq!(workspace.tiling_direction(), TilingDirection::Horizontal);
    assert_eq!(split.child_count(), 2);
  }

  #[test]
  fn wraps_window_of_tiles_in_split() {
    let (_monitor, workspace, windows) =
      mock_workspace(TilingLayout::Tiles);

    let changed = toggle_window_direction(
      windows[1].clone(),
      &mut mock_state(),
      &GapsConfig::default(),
    )
    .unwrap();

    assert_ne!(changed.id(), workspace.id());
    assert_eq!(changed.tiling_direction(), TilingDirection::Vertical);
    assert_eq!(workspace.tiling_direction(), TilingDirection::Horizontal);
    assert!(workspace.children()[1].is_split());
  }
}
