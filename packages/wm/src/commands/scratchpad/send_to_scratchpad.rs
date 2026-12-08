use tracing::info;

use super::{hide_scratchpad, release_scratchpad, show_scratchpad};
use crate::{
  models::WindowContainer,
  scratchpads::ScratchpadEntry,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Hides the window in a scratchpad, to be shown again with
/// `toggle-scratchpad`.
///
/// Without a name, the window joins the stash (at its end, or in its
/// place if it's already there) and becomes its current window. With a
/// name, the window becomes that scratchpad. A window the scratchpad had
/// before stops being a scratchpad, and is shown on the focused
/// workspace if it was hidden.
pub fn send_to_scratchpad(
  window: WindowContainer,
  name: Option<&str>,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  info!(
    "Sending window to scratchpad {}: {window}",
    name.unwrap_or("unnamed")
  );

  let window_id = window.id();

  let displaced = state.scratchpads.insert(ScratchpadEntry::new(
    name.map(ToString::to_string),
    window_id,
    window.native().clone(),
  ));

  // A window sent to the stash is the one `toggle-scratchpad` shows next.
  state.scratchpads.set_stash_current(window_id);

  hide_scratchpad(window, state, config)?;

  // The window that the scratchpad had before becomes a normal window.
  // A hidden one can't be left hidden, since nothing could show it
  // again, so it's shown as an unnamed scratchpad window first.
  if let Some(displaced) = displaced {
    let displaced_id = displaced.window_id;
    let is_stashed = displaced.is_stashed();

    state.scratchpads.insert(ScratchpadEntry {
      name: None,
      ..displaced
    });

    if is_stashed {
      show_scratchpad(displaced_id, state, config)?;
    }

    // Releasing it also stops it from being kept on top.
    if !release_scratchpad(displaced_id, state, config) {
      anyhow::bail!("Displaced scratchpad window was removed.");
    }
  }

  Ok(())
}
