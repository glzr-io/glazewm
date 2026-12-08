use anyhow::Context;
use tracing::{info, warn};
#[cfg(target_os = "windows")]
use wm_common::HideMethod;
use wm_common::{DisplayState, WindowState};
#[cfg(target_os = "windows")]
use wm_platform::NativeWindowWindowsExt;

use super::has_scratchpad_focus;
#[cfg(target_os = "windows")]
use crate::animations::AnimationKind;
use crate::{
  commands::{
    container::{detach_container, set_focused_descendant},
    window::update_window_state,
    workspace::deactivate_workspace,
  },
  models::{Container, NonTilingWindow, WindowContainer, Workspace},
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Hides a shown scratchpad window.
///
/// The window is made floating (if it isn't already), hidden with the
/// configured hide method, and detached from the container tree until
/// it's shown again. Focus moves to the next window on its workspace.
pub fn hide_scratchpad(
  window: WindowContainer,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let window_id = window.id();

  // Hidden windows are kept floating, so that they can be detached
  // without changing the layout of their workspace later.
  let window = if matches!(window.state(), WindowState::Floating(_)) {
    window
  } else {
    let floating =
      config.value.window_behavior.state_defaults.floating.clone();
    update_window_state(
      window,
      WindowState::Floating(floating),
      state,
      config,
    )?
  };

  info!("Hiding scratchpad window: {window}");

  let WindowContainer::NonTilingWindow(window) = window else {
    anyhow::bail!("Scratchpad window is not floating.");
  };

  let workspace = window.workspace().context("No workspace.")?;

  // Get the container to focus once the window is removed. This is `None`
  // if the window isn't focused, e.g. when it hides because another
  // window got focus, which then keeps it.
  let focus_target = focus_target_after_hide(&window, &workspace, state);

  #[cfg(target_os = "windows")]
  {
    state
      .animations
      .cancel(window.native().id(), AnimationKind::Move);
    state
      .animations
      .cancel(window.native().id(), AnimationKind::Focus);
  }

  hide_native_window(&window, &workspace, state, config);

  detach_container(window.clone().into())?;
  window.set_display_state(DisplayState::Hidden);
  window.set_active_drag(None);

  // No `WindowUnmanaged` event is emitted: the window is still managed
  // while hidden, and the watcher has to keep it to restore it if the WM
  // crashes. IPC clients see it leave the tree on their next query.

  if let Some(focus_target) = focus_target {
    set_focused_descendant(&focus_target, None);
    state.pending_sync.queue_focus_change();

    // Hiding the window makes the OS move focus elsewhere, which should
    // not override the WM's focus target.
    state.unmanaged_or_minimized_timestamp =
      Some(std::time::Instant::now());
  }

  state.scratchpads.stash(window_id, window);

  // A scratchpad can be hidden on a workspace that isn't displayed (when
  // it hides on focus loss), which is then left empty.
  if !workspace.config().keep_alive
    && !workspace.has_children()
    && !workspace.is_displayed()
  {
    deactivate_workspace(workspace, state)?;
  }

  Ok(())
}

/// Gets the container to focus after hiding a focused scratchpad window.
///
/// This is the container that had focus before the scratchpad was shown,
/// if it's still on the scratchpad's workspace. Otherwise, it's the most
/// recently focused window on that workspace (of any state, unlike when a
/// window closes), or the workspace itself.
///
/// Returns `None` if neither the scratchpad window nor one of its dialogs
/// is focused.
fn focus_target_after_hide(
  window: &NonTilingWindow,
  workspace: &Workspace,
  state: &WmState,
) -> Option<Container> {
  let has_focus = state
    .scratchpads
    .by_window_id(window.id())
    .is_some_and(|entry| has_scratchpad_focus(entry, state));

  if !has_focus {
    return None;
  }

  let prev_focus = state
    .scratchpads
    .by_window_id(window.id())
    .and_then(|entry| entry.prev_focus_id)
    .and_then(|id| state.container_by_id(id))
    .filter(|container| {
      container.id() != window.id()
        && container
          .workspace()
          .is_some_and(|other| other.id() == workspace.id())
        && !is_minimized(container)
    });

  if prev_focus.is_some() {
    return prev_focus;
  }

  workspace
    .descendant_focus_order()
    .filter(|descendant| descendant.id() != window.id())
    .find(|descendant| {
      descendant.as_window_container().is_ok() && !is_minimized(descendant)
    })
    .or_else(|| Some(workspace.clone().into()))
}

/// Whether the container is a minimized window.
fn is_minimized(container: &Container) -> bool {
  container
    .as_window_container()
    .is_ok_and(|window| window.state() == WindowState::Minimized)
}

/// Hides the native window with the configured hide method. Failures are
/// logged, since the window might already be gone.
fn hide_native_window(
  window: &NonTilingWindow,
  workspace: &Workspace,
  state: &WmState,
  // LINT: `config` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  config: &UserConfig,
) {
  // On macOS, `HideMethod::PlaceInCorner` is the only hide method.
  #[cfg(target_os = "windows")]
  {
    let hide_method = &config.value.general.hide_method;
    let native = window.native();

    let result = match hide_method {
      HideMethod::Cloak => native.set_cloaked(true).and_then(|()| {
        if config.value.general.show_all_in_taskbar {
          Ok(())
        } else {
          native.set_taskbar_visibility(false)
        }
      }),
      HideMethod::Hide => native.hide(),
      HideMethod::PlaceInCorner => Ok(()),
    };

    if let Err(err) = result {
      warn!("Failed to hide scratchpad window: {err}");
    }

    if *hide_method != HideMethod::PlaceInCorner {
      return;
    }
  }

  let Some((monitor, hide_corner)) =
    workspace.monitor().and_then(|monitor| {
      state
        .monitors_by_hide_corner()
        .into_iter()
        .find(|(other, _)| other.id() == monitor.id())
    })
  else {
    warn!("No monitor to hide scratchpad window on.");
    return;
  };

  let hidden_frame = hide_corner.hidden_frame(
    &monitor.native_properties().working_area,
    &window.native_properties().frame,
  );

  if let Err(err) = window.native().set_frame(&hidden_frame) {
    warn!("Failed to hide scratchpad window: {err}");
  }
}
