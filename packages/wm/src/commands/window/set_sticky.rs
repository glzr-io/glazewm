use tracing::info;
use wm_common::{FloatingStateConfig, WindowState};

use super::update_window_state;
use crate::{
  models::{NonTilingWindow, Sticky, WindowContainer},
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Makes a window sticky or no longer sticky.
///
/// A sticky window stays on screen when its monitor switches to another
/// workspace (see `follow_workspace_switches`), and is kept on top of
/// other windows, so it isn't hidden behind the windows of the workspaces
/// it follows to. Only floating windows are sticky, so a tiling window is
/// made floating first, and a fullscreen or minimized window goes back to
/// floating when it's restored.
///
/// Once it's no longer sticky, a floating window is kept on top only if
/// it was before it was made sticky (or, if it wasn't floating then, if
/// floating windows are by default), or if it's a scratchpad.
pub fn set_sticky(
  window: WindowContainer,
  is_sticky: bool,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let floating_default =
    &config.value.window_behavior.state_defaults.floating;

  // A scratchpad is kept on top as long as it's one, whether it's sticky
  // or not (see `release_scratchpad`).
  let is_scratchpad =
    state.scratchpads.by_window_id(window.id()).is_some();

  // Whether it's kept on top now, to restore later.
  let shown_on_top_before = on_top_before(
    &window.state(),
    window.prev_state().as_ref(),
    is_scratchpad,
  );

  let window = match window {
    WindowContainer::TilingWindow(_) if is_sticky => update_window_state(
      window,
      WindowState::Floating(floating_default.clone()),
      state,
      config,
    )?,
    _ => window,
  };

  let WindowContainer::NonTilingWindow(non_tiling) = &window else {
    return Ok(());
  };

  if non_tiling.is_sticky() == is_sticky {
    // Already sticky: still make sure it's on top.
    keep_sticky_state(non_tiling, config);
    state.pending_sync.queue_container_to_redraw(window.clone());
    return Ok(());
  }

  info!("Setting window sticky to {is_sticky}: {window}");

  if is_sticky {
    non_tiling.set_sticky(Some(Sticky {
      shown_on_top_before,
    }));
    keep_sticky_state(non_tiling, config);
  } else {
    let sticky = non_tiling.sticky().unwrap_or_default();
    non_tiling.set_sticky(None);

    // Also for the state it goes back to, e.g. from fullscreen.
    let unstuck = |state: WindowState| match state {
      WindowState::Floating(floating) => {
        WindowState::Floating(unstuck_floating(
          &floating,
          sticky,
          floating_default,
          is_scratchpad,
        ))
      }
      other => other,
    };

    non_tiling.set_state(unstuck(non_tiling.state()));

    if let Some(prev_state) = non_tiling.prev_state() {
      non_tiling.set_prev_state(unstuck(prev_state));
    }
  }

  state.pending_sync.queue_container_to_redraw(window.clone());
  Ok(())
}

/// Keeps a sticky window on top while it's floating, and makes it go back
/// to floating (on top) when it's restored from fullscreen or minimized,
/// rather than to tiling (which would clear the flag).
///
/// Called whenever a sticky window's state could change, since a state
/// change can drop the on-top setting, and restoring otherwise falls back
/// to the default state when its previous state is unknown or minimized.
/// The caller redraws the window.
pub fn keep_sticky_state(window: &NonTilingWindow, config: &UserConfig) {
  if !window.is_sticky() {
    return;
  }

  if let WindowState::Floating(floating) = window.state() {
    if !floating.shown_on_top {
      window.set_state(WindowState::Floating(on_top(&floating)));
    }
  }

  if let Some(prev_state) = sticky_prev_state(
    &window.state(),
    window.prev_state().as_ref(),
    &config.value.window_behavior.state_defaults.floating,
  ) {
    window.set_prev_state(prev_state);
  }
}

/// Gets the previous state a sticky window needs so that it's restored
/// to floating on top or to fullscreen, or `None` if its previous state
/// already does (or it's floating, so it isn't restored).
fn sticky_prev_state(
  state: &WindowState,
  prev_state: Option<&WindowState>,
  floating_default: &FloatingStateConfig,
) -> Option<WindowState> {
  if matches!(state, WindowState::Floating(_)) {
    return None;
  }

  match prev_state {
    Some(WindowState::Fullscreen(_)) => None,
    Some(WindowState::Floating(floating)) if floating.shown_on_top => None,
    Some(WindowState::Floating(floating)) => {
      Some(WindowState::Floating(on_top(floating)))
    }
    _ => Some(WindowState::Floating(on_top(floating_default))),
  }
}

/// Gets whether a window about to be made sticky is kept on top, from its
/// floating state or else the floating state it's restored to, so that
/// it's kept on top again once it's no longer sticky.
///
/// Returns `None` if it's neither floating nor restored to floating, or
/// if it's a scratchpad, which is kept on top for being one instead.
fn on_top_before(
  state: &WindowState,
  prev_state: Option<&WindowState>,
  is_scratchpad: bool,
) -> Option<bool> {
  if is_scratchpad {
    return None;
  }

  match (state, prev_state) {
    (WindowState::Floating(floating), _)
    | (_, Some(WindowState::Floating(floating))) => {
      Some(floating.shown_on_top)
    }
    _ => None,
  }
}

/// Gets the floating state of a window that's no longer sticky: kept on
/// top if it's a scratchpad, or if it was before it was made sticky, or
/// else as floating windows are by default.
fn unstuck_floating(
  floating: &FloatingStateConfig,
  sticky: Sticky,
  floating_default: &FloatingStateConfig,
  is_scratchpad: bool,
) -> FloatingStateConfig {
  FloatingStateConfig {
    shown_on_top: is_scratchpad
      || sticky
        .shown_on_top_before
        .unwrap_or(floating_default.shown_on_top),
    ..floating.clone()
  }
}

/// Gets the floating state kept on top of other windows.
fn on_top(floating: &FloatingStateConfig) -> FloatingStateConfig {
  FloatingStateConfig {
    shown_on_top: true,
    ..floating.clone()
  }
}

/// Whether the window is sticky. Tiling windows never are.
pub fn is_sticky(window: &WindowContainer) -> bool {
  window
    .as_non_tiling_window()
    .is_some_and(NonTilingWindow::is_sticky)
}

#[cfg(test)]
mod tests {
  use wm_common::{
    FloatingStateConfig, FullscreenStateConfig, WindowState,
  };

  use super::{
    on_top, on_top_before, sticky_prev_state, unstuck_floating,
  };
  use crate::models::Sticky;

  /// Gets a floating state, kept on top or not.
  fn floating(shown_on_top: bool) -> FloatingStateConfig {
    FloatingStateConfig {
      centered: true,
      shown_on_top,
    }
  }

  #[test]
  fn restores_sticky_window_to_floating_on_top() {
    let default = floating(false);
    let fullscreen =
      WindowState::Fullscreen(FullscreenStateConfig::default());
    let expected = Some(WindowState::Floating(floating(true)));

    // Fullscreen or minimized with no previous state, one that would
    // restore to tiling (or to minimized, which falls back to tiling), or
    // floating but not on top.
    for prev_state in [
      None,
      Some(WindowState::Tiling),
      Some(WindowState::Minimized),
      Some(WindowState::Floating(floating(false))),
    ] {
      assert_eq!(
        sticky_prev_state(&fullscreen, prev_state.as_ref(), &default),
        expected
      );
      assert_eq!(
        sticky_prev_state(
          &WindowState::Minimized,
          prev_state.as_ref(),
          &default
        ),
        expected
      );
    }
  }

  #[test]
  fn keeps_restore_state_that_is_already_right() {
    let default = floating(false);
    let fullscreen =
      WindowState::Fullscreen(FullscreenStateConfig::default());

    // Minimized from fullscreen goes back to fullscreen.
    assert_eq!(
      sticky_prev_state(
        &WindowState::Minimized,
        Some(&fullscreen),
        &default
      ),
      None
    );

    // Already restores to floating on top.
    assert_eq!(
      sticky_prev_state(
        &fullscreen,
        Some(&WindowState::Floating(floating(true))),
        &default
      ),
      None
    );

    // A floating window isn't restored, so its previous state is kept.
    assert_eq!(
      sticky_prev_state(
        &WindowState::Floating(floating(true)),
        Some(&WindowState::Tiling),
        &default
      ),
      None
    );
  }

  #[test]
  fn sticky_window_is_kept_on_top() {
    assert!(on_top(&floating(false)).shown_on_top);
    assert!(on_top(&floating(false)).centered);
  }

  #[test]
  fn unsticking_restores_previous_on_top_setting() {
    let stuck = floating(true);

    let was_not_on_top = Sticky {
      shown_on_top_before: Some(false),
    };
    assert!(
      !unstuck_floating(&stuck, was_not_on_top, &floating(true), false)
        .shown_on_top
    );

    let was_on_top = Sticky {
      shown_on_top_before: Some(true),
    };
    assert!(
      unstuck_floating(&stuck, was_on_top, &floating(false), false)
        .shown_on_top
    );
  }

  #[test]
  fn unsticking_window_that_was_tiling_uses_floating_default() {
    let was_tiling = Sticky {
      shown_on_top_before: None,
    };

    assert!(
      !unstuck_floating(
        &floating(true),
        was_tiling,
        &floating(false),
        false
      )
      .shown_on_top
    );
    assert!(
      unstuck_floating(
        &floating(true),
        was_tiling,
        &floating(true),
        false
      )
      .shown_on_top
    );
  }

  #[test]
  fn unsticking_scratchpad_keeps_it_on_top() {
    let was_not_on_top = Sticky {
      shown_on_top_before: Some(false),
    };

    assert!(
      unstuck_floating(
        &floating(true),
        was_not_on_top,
        &floating(false),
        true
      )
      .shown_on_top
    );
  }

  #[test]
  fn records_on_top_setting_from_state_or_restore_state() {
    let fullscreen =
      WindowState::Fullscreen(FullscreenStateConfig::default());
    let not_on_top = WindowState::Floating(floating(false));
    let on_top_state = WindowState::Floating(floating(true));

    assert_eq!(on_top_before(&not_on_top, None, false), Some(false));
    assert_eq!(
      on_top_before(&on_top_state, Some(&not_on_top), false),
      Some(true)
    );

    // Fullscreen or minimized from floating: the floating one it's
    // restored to.
    assert_eq!(
      on_top_before(&fullscreen, Some(&not_on_top), false),
      Some(false)
    );
    assert_eq!(
      on_top_before(&WindowState::Minimized, Some(&on_top_state), false),
      Some(true)
    );

    // Not floating at all.
    assert_eq!(
      on_top_before(&WindowState::Tiling, Some(&fullscreen), false),
      None
    );
    assert_eq!(on_top_before(&fullscreen, None, false), None);
  }

  #[test]
  fn records_nothing_for_scratchpad() {
    assert_eq!(
      on_top_before(&WindowState::Floating(floating(true)), None, true),
      None
    );
  }
}
