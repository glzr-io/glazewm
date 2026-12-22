use wm_common::WmEvent;

use crate::{
  commands::container::{
    detach_closed_window, flatten_child_split_containers,
    set_focused_descendant,
  },
  models::WindowContainer,
  traits::{CommonGetters, PositionGetters, WindowGetters},
  wm_state::WmState,
};

/// Stop managing a closed window without rebalancing the layout.
#[allow(clippy::needless_pass_by_value)]
pub fn unmanage_window(
  window: WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  // Create iterator of parent, grandparent, and great-grandparent.
  let ancestors = window.ancestors().take(3).collect::<Vec<_>>();

  // Get container to switch focus to after the window has been removed.
  let focus_target = state.focus_target_after_removal(&window);

  // Track leaves rather than splits, which may disappear during cleanup.
  let mut bounds = Vec::new();
  if window.is_tiling_window() {
    if let Some(group) = window
      .ancestors()
      .find(|parent| !parent.is_split() || parent.child_count() > 1)
    {
      for tile in group.descendants().filter(|child| {
        child.is_tiling_window() && child.id() != window.id()
      }) {
        let rect = tile.to_rect().ok();
        bounds.push((tile, rect));
      }
    }
  }

  detach_closed_window(&window)?;

  // Floating windows don't participate in splits or affect tile bounds.
  if window.is_tiling_window() {
    for ancestor in ancestors.iter().rev() {
      flatten_child_split_containers(ancestor)?;
    }
  }

  state.emit_event(WmEvent::WindowUnmanaged {
    unmanaged_id: window.id(),
    #[allow(clippy::cast_possible_wrap, clippy::unnecessary_cast)]
    unmanaged_handle: window.native().id().0 as isize,
  });

  // Reassign focus to suitable target.
  if let Some(focus_target) = focus_target {
    set_focused_descendant(&focus_target, None);
    state.pending_sync.queue_focus_change();
    state.unmanaged_or_minimized_timestamp =
      Some(std::time::Instant::now());
  }

  // Redraw conservatively if either rectangle is unavailable.
  for (tile, before) in bounds {
    if before.is_none() || before != tile.to_rect().ok() {
      state.pending_sync.queue_container_to_redraw(tile);
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_common::{GapsConfig, TilingDirection, TilingStrategy};
  use wm_platform::{LengthValue, Rect};

  use super::unmanage_window;
  use crate::{
    commands::container::attach_container,
    models::{
      Monitor, NonTilingWindow, SplitContainer, TilingWindow, Workspace,
    },
    traits::{CommonGetters, PositionGetters, TilingSizeGetters},
    wm_state::WmState,
  };

  /// Only the right tile should grow when the middle tile closes.
  #[test]
  fn closing_middle_tile_preserves_left_divider() -> anyhow::Result<()> {
    let gaps = GapsConfig {
      inner_gap: LengthValue::from_px(10),
      ..GapsConfig::default()
    };
    let tile = || TilingWindow::mock().gaps_config(gaps.clone()).call();
    let (left, middle, right) = (tile(), tile(), tile());
    let workspace = Workspace::mock()
      .gaps_config(gaps)
      .tiling_containers(vec![
        left.clone().into(),
        middle.clone().into(),
        right.clone().into(),
      ])
      .call();
    let monitor = Monitor::mock()
      .working_area(Rect::from_xy(0, 0, 1020, 800))
      .workspaces(vec![workspace])
      .call();
    let mut state = WmState::mock().monitors(vec![monitor]).call();

    // Simulate custom widths after insertion, with two 10 px gaps.
    left.set_tiling_size(0.4);
    middle.set_tiling_size(0.2);
    right.set_tiling_size(0.4);
    let left_before = left.to_rect()?;
    assert_eq!(left_before, Rect::from_xy(0, 0, 400, 800));
    assert_eq!(middle.to_rect()?, Rect::from_xy(410, 0, 200, 800));
    assert_eq!(right.to_rect()?, Rect::from_xy(620, 0, 400, 800));

    unmanage_window(middle.into(), &mut state)?;

    assert_eq!(left.to_rect()?, left_before, "left divider moved");
    assert_eq!(right.to_rect()?, Rect::from_xy(410, 0, 610, 800));
    let redraw = state.windows_to_redraw();
    assert_eq!(redraw.len(), 1);
    assert_eq!(redraw[0].id(), right.id());
    Ok(())
  }

  /// Closing the last tile in a column grows only its upper neighbor.
  #[test]
  fn closing_bottom_tile_preserves_scaled_gap() -> anyhow::Result<()> {
    let gaps = GapsConfig {
      inner_gap: LengthValue::from_px(5),
      ..GapsConfig::default()
    };
    let workspace = Workspace::mock()
      .tiling_direction(TilingDirection::Vertical)
      .gaps_config(gaps.clone())
      .call();
    let monitor = Monitor::mock()
      .working_area(Rect::from_xy(0, 0, 800, 920))
      .scale_factor(2.0)
      .workspaces(vec![workspace.clone()])
      .call();
    let mut state = WmState::mock().monitors(vec![monitor]).call();
    let tile = || TilingWindow::mock().gaps_config(gaps.clone()).call();
    let (top, middle, bottom) = (tile(), tile(), tile());
    for window in [&top, &middle, &bottom] {
      attach_container(
        &window.as_container(),
        &workspace.as_container(),
        None,
        &TilingStrategy::Equal,
      )?;
    }
    let before = top.to_rect()?;
    unmanage_window(bottom.into(), &mut state)?;

    assert_eq!(top.to_rect()?, before);
    assert_eq!(middle.to_rect()?.top, before.bottom + 10);
    assert!((middle.to_rect()?.bottom - 920).abs() <= 1);
    assert_eq!(state.windows_to_redraw(), vec![middle.into()]);
    Ok(())
  }

  /// Closing the master expands the adjacent group, not the entire stack.
  #[test]
  fn repeated_closes_stay_local_to_the_split() -> anyhow::Result<()> {
    let first = TilingWindow::mock().call();
    let top = TilingWindow::mock().call();
    let bottom = TilingWindow::mock().call();
    let last = TilingWindow::mock().call();
    let group = SplitContainer::mock()
      .tiling_direction(TilingDirection::Vertical)
      .tiling_containers(vec![top.clone().into(), bottom.clone().into()])
      .call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![
        first.clone().into(),
        group.clone().into(),
        last.clone().into(),
      ])
      .call();
    let floating = NonTilingWindow::mock().call();
    attach_container(
      &floating.as_container(),
      &workspace.as_container(),
      Some(1),
      &TilingStrategy::MasterStack,
    )?;
    let monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();
    let mut state = WmState::mock().monitors(vec![monitor]).call();
    let last_before = last.to_rect()?;
    unmanage_window(first.into(), &mut state)?;
    assert_eq!(group.tiling_size(), 0.75);
    assert_eq!(top.tiling_size(), 0.5);
    assert_eq!(bottom.tiling_size(), 0.5);
    assert_eq!(last.to_rect()?, last_before);
    assert_eq!(state.windows_to_redraw().len(), 2);
    assert!(top.has_focus(None));

    state.pending_sync.clear();
    unmanage_window(floating.into(), &mut state)?;
    assert_eq!(state.windows_to_redraw(), []);
    unmanage_window(top.into(), &mut state)?;
    assert_eq!(bottom.to_rect()?, group.to_rect()?);
    assert_eq!(last.to_rect()?, last_before);
    assert_eq!(state.windows_to_redraw(), vec![bottom.clone().into()]);

    unmanage_window(bottom.into(), &mut state)?;
    assert!(group.is_detached());
    assert_eq!(last.to_rect()?, workspace.to_rect()?);
    unmanage_window(last.into(), &mut state)?;
    assert!(!workspace.has_children());
    assert!(workspace.has_focus(None));
    Ok(())
  }
}
