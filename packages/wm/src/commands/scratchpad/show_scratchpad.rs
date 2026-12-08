use anyhow::Context;
use tracing::info;
use uuid::Uuid;
use wm_common::{FloatingStateConfig, WindowState};

use super::{
  is_dialog_of, remembers_placement, scratchpad_placement, shown_position,
};
use crate::{
  animations::ScratchpadReveal,
  commands::{
    container::{attach_container, set_focused_descendant},
    window::{move_window_to_workspace, update_window_state},
  },
  models::{NonTilingWindow, WindowContainer, Workspace, WorkspaceTarget},
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Shows a scratchpad window on the focused workspace, floating on top
/// at the scratchpad's position, and focuses it.
///
/// The window is either hidden (and attached back to the container tree)
/// or already shown, in which case it is moved to the focused workspace
/// if needed and put back in place.
///
/// The container focused beforehand is remembered, to get focus back
/// when the scratchpad is hidden.
pub fn show_scratchpad(
  window_id: Uuid,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let focused = state.focused_container();

  let target_workspace = focused
    .as_ref()
    .and_then(CommonGetters::workspace)
    .context("No focused workspace.")?;

  let entry = state
    .scratchpads
    .by_window_id(window_id)
    .context("Window is not a scratchpad.")?;
  let name = entry.name.clone();
  let native = entry.native.clone();
  let key = entry.placement_key();

  // Without `remember_placement`, it's shown at its configured placement
  // each time, so where the user moved or docked it last time no longer
  // applies.
  if !remembers_placement(entry, config) {
    state.scratchpads.forget_placement(&key);
  }

  let entry = state
    .scratchpads
    .by_window_id(window_id)
    .context("Window is not a scratchpad.")?;
  let reveal_position = shown_position(entry, state, config);

  info!(
    "Showing scratchpad: {}",
    name.as_deref().unwrap_or("unnamed")
  );

  // Keep the previous focus target if the scratchpad or one of its
  // dialogs is focused, e.g. when it's shown again while already
  // focused. Focus shouldn't go back to its own dialog once it's hidden.
  if let Some(focused) = focused.filter(|focused| {
    focused.id() != window_id
      && !focused
        .as_window_container()
        .is_ok_and(|focused| is_dialog_of(&focused.native(), &native))
  }) {
    state
      .scratchpads
      .set_prev_focus(window_id, Some(focused.id()));
  }

  let window =
    if let Some(stashed) = state.scratchpads.take_stashed(window_id) {
      // Only hidden windows slide in, from the edge they're shown at. A
      // shown one is just put in place.
      if config.value.animations.scratchpad.enabled {
        state.pending_scratchpad_reveal =
          Some(ScratchpadReveal::new(window_id, reveal_position));
      }

      attach_stashed_window(stashed, &target_workspace, state)?
    } else {
      bring_to_workspace(window_id, &target_workspace, state, config)?
    };

  let window = update_window_state(
    window,
    WindowState::Floating(FloatingStateConfig {
      centered: false,
      shown_on_top: true,
    }),
    state,
    config,
  )?;

  let entry = state
    .scratchpads
    .by_window_id(window_id)
    .context("Window is not a scratchpad.")?;

  let placement = scratchpad_placement(
    entry,
    &window,
    &target_workspace,
    state,
    config,
  )?;

  window.set_floating_placement(placement);
  window.set_has_custom_floating_placement(true);

  set_focused_descendant(&window.clone().into(), None);

  state
    .pending_sync
    .queue_focus_change()
    .queue_container_to_redraw(window)
    .queue_workspace_to_reorder(target_workspace);

  Ok(())
}

/// Attaches a hidden scratchpad window back to the container tree, at
/// the end of the given workspace.
fn attach_stashed_window(
  stashed: NonTilingWindow,
  workspace: &Workspace,
  state: &WmState,
) -> anyhow::Result<WindowContainer> {
  // The hidden window keeps its last position, so the DPI of the monitor
  // it was on can be compared to the target monitor's.
  let has_dpi_difference = state
    .nearest_monitor(&stashed.native())
    .and_then(|monitor| {
      monitor.has_dpi_difference(&workspace.clone().into()).ok()
    })
    .unwrap_or(false);

  if has_dpi_difference {
    stashed.set_has_pending_dpi_adjustment(true);
  }

  attach_container(
    &stashed.clone().into(),
    &workspace.clone().into(),
    Some(workspace.child_count()),
  )?;

  Ok(stashed.into())
}

/// Moves a shown scratchpad window to the given workspace, if it's on
/// another one.
fn bring_to_workspace(
  window_id: Uuid,
  workspace: &Workspace,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  let window = scratchpad_window(window_id, state)?;
  let current_workspace = window.workspace().context("No workspace.")?;

  if current_workspace.id() == workspace.id() {
    return Ok(window);
  }

  move_window_to_workspace(
    window,
    WorkspaceTarget::Name(workspace.config().name),
    state,
    config,
  )?;

  scratchpad_window(window_id, state)
}

/// Gets a shown scratchpad window from the container tree.
fn scratchpad_window(
  window_id: Uuid,
  state: &WmState,
) -> anyhow::Result<WindowContainer> {
  state
    .container_by_id(window_id)
    .and_then(|container| container.as_window_container().ok())
    .context("Scratchpad window is not in the container tree.")
}
