use std::time::Instant;

use anyhow::Context;
use tracing::info;
use uuid::Uuid;

use super::{
  hide_scratchpad, is_dialog_of, show_scratchpad, show_stash_window,
};
use crate::{
  commands::general::shell_exec,
  models::WindowContainer,
  scratchpads::ScratchpadEntry,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// What `toggle-scratchpad` does with a scratchpad window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ToggleAction {
  /// Show the window on the focused workspace and focus it.
  Show,

  /// Hide the window.
  Hide,
}

/// Shows or hides a scratchpad.
///
/// With a name, toggles that scratchpad. Otherwise, toggles the stash's
/// current window (one of the windows sent to the scratchpad without a
/// name).
pub fn toggle_scratchpad(
  name: Option<&str>,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  match name {
    Some(name) => toggle_named_scratchpad(name, state, config),
    None => toggle_unnamed_scratchpad(state, config),
  }
}

/// Toggles the named scratchpad.
///
/// A focused scratchpad is hidden. Otherwise it's shown (or brought to
/// the focused workspace) and focused, also while one of its dialogs is
/// focused, so that the toggle doesn't leave the dialog behind. If the
/// scratchpad has no window yet, a matching window becomes the scratchpad:
/// one in the stash, else any other open window (unless the user turned it
/// back into a normal window). Otherwise, its `launch` command is run.
fn toggle_named_scratchpad(
  name: &str,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let focused_id = state.focused_container().map(|focused| focused.id());

  if let Some(entry) = state.scratchpads.by_name(name) {
    let window_id = entry.window_id;
    let is_focused = !entry.is_stashed() && focused_id == Some(window_id);

    return match toggle_action(is_focused) {
      ToggleAction::Hide => {
        let window = state
          .container_by_id(window_id)
          .and_then(|container| container.as_window_container().ok())
          .context("Scratchpad window is not in the container tree.")?;

        hide_scratchpad(window, state, config)
      }
      ToggleAction::Show => show_scratchpad(window_id, state, config),
    };
  }

  let scratchpad_config = config
    .scratchpad_config(name)
    .with_context(|| {
      format!("No scratchpad named '{name}' in the config.")
    })?
    .clone();

  // A matching window in the stash, hidden or shown, becomes this
  // scratchpad, keeping it hidden until it's shown below.
  let stashed_match = state
    .scratchpads
    .entries()
    .iter()
    .filter(|entry| entry.name.is_none())
    .find(|entry| {
      let window: Option<WindowContainer> = match &entry.stashed {
        Some(stashed) => Some(stashed.clone().into()),
        None => state
          .container_by_id(entry.window_id)
          .and_then(|container| container.as_window_container().ok()),
      };

      window.is_some_and(|window| {
        UserConfig::window_matches(
          &window,
          &scratchpad_config.match_window,
        )
      })
    })
    .cloned();

  if let Some(entry) = stashed_match {
    info!(
      "Using stash window for scratchpad '{name}': {:?}",
      entry.native.id()
    );

    let window_id = entry.window_id;
    state.scratchpads.insert(ScratchpadEntry {
      name: Some(name.to_string()),
      ..entry
    });

    return show_scratchpad(window_id, state, config);
  }

  // Use an existing window that matches, e.g. one that was open before
  // the WM started. Windows the user turned back into normal windows
  // stay where they put them.
  let matching_window = state.windows().into_iter().find(|window| {
    state.scratchpads.by_window_id(window.id()).is_none()
      && !state.scratchpads.is_released(window.id())
      && UserConfig::window_matches(
        window,
        &scratchpad_config.match_window,
      )
  });

  if let Some(window) = matching_window {
    info!("Using existing window for scratchpad '{name}': {window}");

    state.scratchpads.insert(ScratchpadEntry::new(
      Some(name.to_string()),
      window.id(),
      window.native().clone(),
    ));

    return show_scratchpad(window.id(), state, config);
  }

  let launch = scratchpad_config.launch.with_context(|| {
    format!("No window matches scratchpad '{name}' and it has no `launch` command.")
  })?;

  let now = Instant::now();

  if state
    .scratchpads
    .pending_launches(now)
    .iter()
    .any(|pending| pending == name)
  {
    info!("Scratchpad '{name}' is still launching.");
    return Ok(());
  }

  info!("Launching scratchpad '{name}': {launch}");
  shell_exec(&launch, false, state)?;
  state.scratchpads.start_launch(name, now);

  Ok(())
}

/// Toggles the stash's current window (see `stash_toggle_target`).
fn toggle_unnamed_scratchpad(
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let focused = state.focused_container();
  let focused_id = focused.as_ref().map(CommonGetters::id);
  let focused_native = focused
    .and_then(|focused| focused.as_window_container().ok())
    .map(|window| window.native().clone());

  let shown_stash_entries = state
    .scratchpads
    .entries()
    .iter()
    .filter(|entry| entry.name.is_none() && !entry.is_stashed());

  // A shown stash window that has focus.
  let focused_stash_window = shown_stash_entries
    .clone()
    .find(|entry| Some(entry.window_id) == focused_id)
    .map(|entry| entry.window_id);

  // A shown stash window whose dialog has focus, like a named scratchpad,
  // is focused again instead of hidden or swapped for the current window,
  // which would leave the dialog behind.
  let dialog_owner = shown_stash_entries
    .clone()
    .find(|entry| {
      focused_native
        .as_ref()
        .is_some_and(|focused| is_dialog_of(focused, &entry.native))
    })
    .map(|entry| entry.window_id);

  let Some((window_id, action)) = stash_toggle_target(
    focused_stash_window,
    dialog_owner,
    state.scratchpads.stash_current(),
  ) else {
    info!("No windows in the stash.");
    return Ok(());
  };

  match action {
    ToggleAction::Hide => {
      state.scratchpads.set_stash_current(window_id);

      let window = state
        .container_by_id(window_id)
        .and_then(|container| container.as_window_container().ok())
        .context("Scratchpad window is not in the container tree.")?;

      hide_scratchpad(window, state, config)
    }
    ToggleAction::Show => show_stash_window(window_id, state, config),
  }
}

/// Gets what to do with a named scratchpad: hide it if it's focused,
/// and otherwise show and focus it.
fn toggle_action(is_focused: bool) -> ToggleAction {
  if is_focused {
    ToggleAction::Hide
  } else {
    ToggleAction::Show
  }
}

/// Picks the stash window to toggle: a focused one is hidden (and becomes
/// the stash's current window). Otherwise, the one whose dialog is
/// focused, or else the current one, is shown (or brought to the focused
/// workspace) and focused.
fn stash_toggle_target(
  focused_stash_window: Option<Uuid>,
  dialog_owner: Option<Uuid>,
  current: Option<Uuid>,
) -> Option<(Uuid, ToggleAction)> {
  focused_stash_window
    .map(|window_id| (window_id, ToggleAction::Hide))
    .or_else(|| {
      dialog_owner
        .or(current)
        .map(|window_id| (window_id, ToggleAction::Show))
    })
}

#[cfg(test)]
mod tests {
  use uuid::Uuid;

  use super::{stash_toggle_target, toggle_action, ToggleAction};

  #[test]
  fn hides_named_scratchpad_only_when_focused() {
    assert_eq!(toggle_action(true), ToggleAction::Hide);
    assert_eq!(toggle_action(false), ToggleAction::Show);
  }

  #[test]
  fn hides_focused_stash_window_even_if_not_current() {
    let focused = Uuid::new_v4();

    assert_eq!(
      stash_toggle_target(Some(focused), None, Some(Uuid::new_v4())),
      Some((focused, ToggleAction::Hide))
    );
  }

  #[test]
  fn shows_current_stash_window() {
    let current = Uuid::new_v4();

    assert_eq!(
      stash_toggle_target(None, None, Some(current)),
      Some((current, ToggleAction::Show))
    );
  }

  #[test]
  fn focuses_stash_window_whose_dialog_is_focused() {
    let owner = Uuid::new_v4();

    assert_eq!(
      stash_toggle_target(None, Some(owner), Some(Uuid::new_v4())),
      Some((owner, ToggleAction::Show))
    );
  }

  #[test]
  fn does_nothing_with_empty_stash() {
    assert!(stash_toggle_target(None, None, None).is_none());
  }
}
