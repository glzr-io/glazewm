use tracing::info;
use uuid::Uuid;
use wm_common::{FloatingStateConfig, WindowState};

use crate::{
  commands::window::keep_sticky_state,
  models::Sticky,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Turns a shown scratchpad window back into a normal window.
///
/// Called when the user places the window themselves: by tiling it, or
/// by moving it to another workspace. A window placed like that would
/// otherwise still be hidden by `toggle-scratchpad` or on focus loss, and
/// seem to disappear.
///
/// The window is no longer kept on top of other windows (unless it's
/// sticky), and it isn't
/// adopted again by `toggle-scratchpad`, which launches a new window
/// instead. Only `send-to-scratchpad` makes it a scratchpad again.
///
/// Returns whether the window was a scratchpad.
pub fn release_scratchpad(
  window_id: Uuid,
  state: &mut WmState,
  config: &UserConfig,
) -> bool {
  let Some(entry) = state.scratchpads.remove(window_id) else {
    return false;
  };

  state.scratchpads.mark_released(window_id);

  info!(
    "Window is no longer a scratchpad: {}",
    entry.name.as_deref().unwrap_or("unnamed")
  );

  // Scratchpads are shown on top of other windows. A normal window gets
  // the configured default instead, also for the state it goes back to
  // (e.g. when it's toggled out of tiling).
  if let Some(window) = state
    .container_by_id(window_id)
    .and_then(|container| container.as_window_container().ok())
  {
    let shown_on_top = config
      .value
      .window_behavior
      .state_defaults
      .floating
      .shown_on_top;

    window.set_state(without_on_top(window.state(), shown_on_top));

    if let Some(prev_state) = window.prev_state() {
      window.set_prev_state(without_on_top(prev_state, shown_on_top));
    }

    // A sticky window is still kept on top. Its on-top setting from
    // before was the scratchpad's, so once it's no longer sticky, it gets
    // the configured default instead.
    if let Some(non_tiling) =
      window.as_non_tiling_window().filter(|w| w.is_sticky())
    {
      non_tiling.set_sticky(Some(Sticky {
        shown_on_top_before: None,
      }));
      keep_sticky_state(non_tiling, config);
    }

    state.pending_sync.queue_container_to_redraw(window);
  }

  true
}

/// Gets the state with the floating `shown_on_top` option replaced.
fn without_on_top(state: WindowState, shown_on_top: bool) -> WindowState {
  match state {
    WindowState::Floating(floating) => {
      WindowState::Floating(FloatingStateConfig {
        shown_on_top,
        ..floating
      })
    }
    other => other,
  }
}

#[cfg(test)]
mod tests {
  use wm_common::{FloatingStateConfig, WindowState};

  use super::without_on_top;

  #[test]
  fn replaces_shown_on_top_of_floating_state_only() {
    let floating = WindowState::Floating(FloatingStateConfig {
      centered: true,
      shown_on_top: true,
    });

    assert_eq!(
      without_on_top(floating, false),
      WindowState::Floating(FloatingStateConfig {
        centered: true,
        shown_on_top: false,
      })
    );
    assert_eq!(
      without_on_top(WindowState::Tiling, false),
      WindowState::Tiling
    );
  }
}
