use std::time::Duration;

use wm_platform::{
  NativeWindow, NativeWindowWindowsExt, Rect, WindowZOrder,
  SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSENDCHANGING, SWP_NOSIZE,
  SWP_NOZORDER,
};

use super::{interpolate_rect, AnimationSteps, FinishFn};

/// Builds the steps of an animation that moves a window from `from` to
/// `to`.
///
/// If `animate_size` is `false`, only the position is animated, and the
/// caller should resize the window to the size of `to` before starting the
/// animation. Resizing on every frame makes many apps stutter, so it's
/// reserved for changes where the size is the point (e.g. entering
/// fullscreen). Both rects are outer frames, as passed to `SetWindowPos`.
///
/// The window is held at `from` for `delay` before it starts moving. If
/// `uncloak_on_start` is set, the window is uncloaked once it starts
/// moving, so that it stays hidden while it waits.
pub fn move_animation_steps(
  native: NativeWindow,
  from: Rect,
  to: Rect,
  animate_size: bool,
  delay: Duration,
  uncloak_on_start: bool,
) -> AnimationSteps {
  let frame_native = native.clone();
  let frame_to = to.clone();
  let target = to.clone();

  let on_start = uncloak_on_start.then(|| {
    let start_native = native.clone();

    Box::new(move || {
      if let Err(err) = start_native.set_cloaked(false) {
        tracing::warn!("Failed to uncloak window: {err}");
      }
    }) as FinishFn
  });

  AnimationSteps {
    frame: Box::new(move |eased| {
      let rect = interpolate_rect(&from, &frame_to, eased);
      set_frame(&frame_native, &rect, animate_size)
    }),
    finish: Box::new(move || {
      if let Err(err) = set_frame(&native, &to, true) {
        tracing::warn!("Failed to finish window move animation: {err}");
      }
    }),
    // A cancelled move is always followed by the window being positioned
    // again.
    finish_on_cancel: false,
    target: Some(target),
    delay,
    on_start,
  }
}

/// Moves (and optionally resizes) the window without changing its z-order
/// or making it repaint its frame.
fn set_frame(
  native: &NativeWindow,
  rect: &Rect,
  resize: bool,
) -> anyhow::Result<()> {
  let mut flags = SWP_NOACTIVATE
    | SWP_NOZORDER
    | SWP_NOSENDCHANGING
    | SWP_ASYNCWINDOWPOS;

  if !resize {
    flags |= SWP_NOSIZE;
  }

  native.set_window_pos(&WindowZOrder::Normal, rect, flags)?;
  Ok(())
}
