use anyhow::Context;
use wm_common::{WindowState, WmEvent};
use wm_platform::{LengthValue, Rect};

use crate::{
  commands::container::resize_tiling_container,
  models::{NonTilingWindow, TilingWindow, WindowContainer},
  traits::{
    CommonGetters, PositionGetters, TilingSizeGetters, WindowGetters,
  },
  wm_state::WmState,
};

/// Arbitrary defaults for minimum floating window dimensions.
const MIN_FLOATING_WIDTH: i32 = 250;
const MIN_FLOATING_HEIGHT: i32 = 140;

/// Sets the width and/or height of a tiling or floating window.
///
/// Emits a `WmEvent::WindowResized` event if the window's size changed.
pub fn set_window_size(
  window: &WindowContainer,
  target_width: Option<LengthValue>,
  target_height: Option<LengthValue>,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let is_resized = match window {
    WindowContainer::TilingWindow(window) => {
      set_tiling_window_size(window, target_width, target_height, state)?
    }
    WindowContainer::NonTilingWindow(window) => {
      matches!(window.state(), WindowState::Floating(_))
        && set_floating_window_size(
          window,
          target_width,
          target_height,
          state,
        )?
    }
  };

  if is_resized {
    state.emit_event(WmEvent::WindowResized {
      resized_window: window.to_dto()?,
    });
  }

  Ok(())
}

/// Updates the width and/or height of a tiling window.
///
/// Returns whether the tiling size of the window (or of an ancestor split
/// container) changed.
fn set_tiling_window_size(
  window: &TilingWindow,
  target_width: Option<LengthValue>,
  target_height: Option<LengthValue>,
  state: &mut WmState,
) -> anyhow::Result<bool> {
  let mut is_resized = false;

  if let Some(target_width) = target_width {
    is_resized |=
      set_tiling_window_length(window, &target_width, true, state)?;
  }

  if let Some(target_height) = target_height {
    is_resized |=
      set_tiling_window_length(window, &target_height, false, state)?;
  }

  Ok(is_resized)
}

/// Updates either the width or height of a tiling window.
///
/// Returns whether a tiling size changed.
fn set_tiling_window_length(
  window: &TilingWindow,
  target_length: &LengthValue,
  is_width_resize: bool,
  state: &mut WmState,
) -> anyhow::Result<bool> {
  // When resizing a tiling window, the container to resize can actually be
  // an ancestor split container.
  let container_to_resize = window.container_to_resize(is_width_resize)?;

  if let Some(container_to_resize) = container_to_resize {
    let parent = container_to_resize.parent().context("No parent.")?;
    let (horizontal_gap, vertical_gap) =
      container_to_resize.inner_gaps()?;

    #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
    let parent_length = if is_width_resize {
      parent.to_rect()?.width()
        - horizontal_gap * window.tiling_siblings().count() as i32
    } else {
      parent.to_rect()?.height()
        - vertical_gap * window.tiling_siblings().count() as i32
    };

    // Convert the target length to a tiling size.
    let tiling_size = target_length.to_percentage(parent_length);

    // Skip the resize if the window is already at the target size.
    if container_to_resize.tiling_size() - tiling_size != 0. {
      let size_before = container_to_resize.tiling_size();
      resize_tiling_container(&container_to_resize, tiling_size);

      state
        .pending_sync
        .queue_containers_to_redraw(parent.tiling_children());

      // The size can be clamped back to where it was (e.g. when growing a
      // window that's already at its maximum size).
      return Ok(container_to_resize.tiling_size() - size_before != 0.);
    }
  }

  Ok(false)
}

/// Updates the width and/or height of a floating window.
///
/// Returns whether the size of the window changed.
fn set_floating_window_size(
  window: &NonTilingWindow,
  target_width: Option<LengthValue>,
  target_height: Option<LengthValue>,
  state: &mut WmState,
) -> anyhow::Result<bool> {
  let monitor = window.monitor().context("No monitor")?;
  let monitor_rect = monitor.to_rect()?;
  let window_rect = window.to_rect()?;

  // Prevent resize from making the window smaller than minimum dimensions.
  // Always allow the size to be increased, even if the window would still
  // be within minimum dimension values.
  let length_with_clamp =
    |target_length: Option<i32>, current_length, min_length| {
      target_length.map_or(current_length, |target_length| {
        if target_length >= current_length {
          target_length
        } else {
          target_length.max(min_length)
        }
      })
    };

  let target_width_px = target_width
    .map(|target_width| target_width.to_px(monitor_rect.width(), None));

  let new_width = length_with_clamp(
    target_width_px,
    window_rect.width(),
    MIN_FLOATING_WIDTH,
  );

  let target_height_px = target_height
    .map(|target_height| target_height.to_px(monitor_rect.height(), None));

  let new_height = length_with_clamp(
    target_height_px,
    window_rect.height(),
    MIN_FLOATING_HEIGHT,
  );

  let placement = window.floating_placement();
  let is_resized =
    new_width != placement.width() || new_height != placement.height();

  window.set_floating_placement(Rect::from_xy(
    placement.x(),
    placement.y(),
    new_width,
    new_height,
  ));

  state.pending_sync.queue_container_to_redraw(window.clone());

  Ok(is_resized)
}

#[cfg(test)]
mod tests {
  use tokio::sync::mpsc;
  use wm_common::{ContainerDto, WmEvent};
  use wm_platform::{LengthUnit, LengthValue, Rect};

  use super::set_window_size;
  use crate::{
    models::{Monitor, NonTilingWindow, TilingWindow, Workspace},
    traits::{CommonGetters, TilingSizeGetters},
    wm_state::WmState,
  };

  /// Creates a `LengthValue` from a fraction of the parent's length.
  fn percentage(amount: f32) -> LengthValue {
    LengthValue {
      amount,
      unit: LengthUnit::Percentage,
    }
  }

  /// Returns the window of the next `WmEvent::WindowResized` event, if
  /// one was emitted.
  fn next_resized_window(
    event_rx: &mut mpsc::UnboundedReceiver<WmEvent>,
  ) -> Option<ContainerDto> {
    match event_rx.try_recv() {
      Ok(WmEvent::WindowResized { resized_window }) => {
        Some(resized_window)
      }
      _ => None,
    }
  }

  /// Returns two tiling windows that split a workspace in half.
  fn mock_tiling_windows() -> (TilingWindow, TilingWindow) {
    let first = TilingWindow::mock().tiling_size(0.5).call();
    let second = TilingWindow::mock().tiling_size(0.5).call();

    let workspace = Workspace::mock()
      .tiling_containers(vec![first.clone().into(), second.clone().into()])
      .call();

    Monitor::mock().workspaces(vec![workspace]).call();

    (first, second)
  }

  #[test]
  fn emits_event_when_tiling_window_is_resized() {
    let (mut state, mut event_rx) = WmState::mock();
    let (first, second) = mock_tiling_windows();

    set_window_size(
      &first.clone().into(),
      Some(percentage(0.7)),
      None,
      &mut state,
    )
    .unwrap();

    assert!((first.tiling_size() - 0.7).abs() < f32::EPSILON);
    assert!((second.tiling_size() - 0.3).abs() < 1e-6);

    match next_resized_window(&mut event_rx) {
      Some(ContainerDto::Window(dto)) => assert_eq!(dto.id, first.id()),
      other => panic!("Expected a resized window, got {other:?}."),
    }

    assert!(event_rx.try_recv().is_err());
  }

  #[test]
  fn skips_event_when_tiling_size_is_unchanged() {
    let (mut state, mut event_rx) = WmState::mock();
    let (first, _) = mock_tiling_windows();

    set_window_size(
      &first.clone().into(),
      Some(percentage(0.5)),
      None,
      &mut state,
    )
    .unwrap();

    assert!(event_rx.try_recv().is_err());
  }

  #[test]
  fn skips_event_when_only_tiling_window_is_resized() {
    let (mut state, mut event_rx) = WmState::mock();
    let window = TilingWindow::mock().call();

    let workspace = Workspace::mock()
      .tiling_containers(vec![window.clone().into()])
      .call();

    Monitor::mock().workspaces(vec![workspace]).call();

    set_window_size(
      &window.clone().into(),
      Some(percentage(0.5)),
      None,
      &mut state,
    )
    .unwrap();

    assert!((window.tiling_size() - 1.).abs() < f32::EPSILON);
    assert!(event_rx.try_recv().is_err());
  }

  #[test]
  fn emits_event_when_floating_window_is_resized() {
    let (mut state, mut event_rx) = WmState::mock();
    let window = NonTilingWindow::mock()
      .floating_placement(Rect::from_xy(100, 100, 400, 300))
      .call();

    let workspace = Workspace::mock()
      .non_tiling_windows(vec![window.clone()])
      .call();

    Monitor::mock().workspaces(vec![workspace]).call();

    set_window_size(
      &window.clone().into(),
      Some(LengthValue::from_px(500)),
      None,
      &mut state,
    )
    .unwrap();

    match next_resized_window(&mut event_rx) {
      Some(ContainerDto::Window(dto)) => {
        assert_eq!(dto.id, window.id());
        assert_eq!(dto.width, 500);
      }
      other => panic!("Expected a resized window, got {other:?}."),
    }

    // Setting the same size again isn't a resize.
    set_window_size(
      &window.clone().into(),
      Some(LengthValue::from_px(500)),
      Some(LengthValue::from_px(300)),
      &mut state,
    )
    .unwrap();

    assert!(event_rx.try_recv().is_err());
  }
}
