use anyhow::Context;
use tracing::info;
use uuid::Uuid;

use super::{hide_scratchpad, show_scratchpad};
use crate::{
  scratchpads::StashStep, traits::CommonGetters, user_config::UserConfig,
  wm_state::WmState,
};

/// Shows the stash window after or before the stash's current window
/// (wrapping around), which becomes the current window. With a hidden
/// stash, this shows it.
pub fn cycle_scratchpad(
  step: StashStep,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let Some(target) = state.scratchpads.stash_neighbor(step) else {
    info!("No windows in the stash.");
    return Ok(());
  };

  show_stash_window(target, state, config)
}

/// Shows a window of the stash, which becomes the stash's current window,
/// and hides any other shown stash window, so that the stash shows one
/// window at a time.
pub fn show_stash_window(
  window_id: Uuid,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  // Checked first, so that nothing is hidden if it can't be shown.
  state
    .focused_container()
    .and_then(|focused| focused.workspace())
    .context("No focused workspace.")?;

  let others = state
    .scratchpads
    .entries()
    .iter()
    .filter(|entry| {
      entry.name.is_none()
        && entry.window_id != window_id
        && !entry.is_stashed()
    })
    .filter_map(|entry| state.container_by_id(entry.window_id))
    .filter_map(|container| container.as_window_container().ok())
    .collect::<Vec<_>>();

  for other in others {
    hide_scratchpad(other, state, config)?;
  }

  state.scratchpads.set_stash_current(window_id);
  show_scratchpad(window_id, state, config)
}

/// Moves the stash's current window one place towards the next or
/// previous end of the stash's order. Nothing is shown or hidden.
pub fn reorder_scratchpad(step: StashStep, state: &mut WmState) {
  if !state.scratchpads.reorder_stash_current(step) {
    info!("Stash window is already at that end of the stash.");
  }
}
