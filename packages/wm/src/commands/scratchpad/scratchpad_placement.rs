use anyhow::Context;
use tracing::info;
use wm_common::{ScratchpadPosition, WindowState};
use wm_platform::{Direction, LengthValue, Rect};

use crate::{
  models::{WindowContainer, Workspace},
  scratchpads::{
    dock_action, scratchpad_rect, Dock, DockAction, PlacementKey,
    RelativePlacement, ScratchpadEntry, UndockedPlacement,
  },
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Gets where a scratchpad window is shown on the workspace.
///
/// This is the edge the user docked it to, or else the placement they
/// last gave it, if remembered. Otherwise, it's the placement from its
/// config (see `configured_placement`).
pub fn scratchpad_placement(
  entry: &ScratchpadEntry,
  window: &WindowContainer,
  workspace: &Workspace,
  state: &WmState,
  config: &UserConfig,
) -> anyhow::Result<Rect> {
  let key = entry.placement_key();

  if !remembers_placement(entry, config) {
    return configured_placement(entry, window, workspace, config);
  }

  // A dock is placed again rather than restored from a relative
  // placement, so that pixel sizes and margins stay exact on monitors of
  // other sizes.
  if let Some(dock) = state.scratchpads.dock(&key) {
    return placement_at(dock.edge, entry, workspace, config);
  }

  match state.scratchpads.placement(&key) {
    Some(placement) => {
      Ok(placement.to_rect(&workspace.max_workspace_rect()?))
    }
    None => configured_placement(entry, window, workspace, config),
  }
}

/// Gets the edge a scratchpad window is shown at: the edge it's docked
/// to, or else its configured position.
pub fn shown_position(
  entry: &ScratchpadEntry,
  state: &WmState,
  config: &UserConfig,
) -> ScratchpadPosition {
  state
    .scratchpads
    .dock(&entry.placement_key())
    .filter(|_| remembers_placement(entry, config))
    .map_or_else(|| configured_position(entry, config), |dock| dock.edge)
}

/// Gets the placement of a scratchpad window from its config, ignoring
/// any placement the user gave it.
///
/// A named scratchpad from the config uses its position and size. Other
/// scratchpad windows keep their size and are centered.
pub fn configured_placement(
  entry: &ScratchpadEntry,
  window: &WindowContainer,
  workspace: &Workspace,
  config: &UserConfig,
) -> anyhow::Result<Rect> {
  let has_config = entry
    .name
    .as_deref()
    .and_then(|name| config.scratchpad_config(name))
    .is_some();

  if !has_config {
    let area = workspace.max_workspace_rect()?;

    return Ok(
      window
        .floating_placement()
        .clamp_size(area.width(), area.height())
        .translate_to_center(&area),
    );
  }

  placement_at(
    configured_position(entry, config),
    entry,
    workspace,
    config,
  )
}

/// Docks a shown scratchpad window to an edge of its workspace, or takes
/// it off the edge, when it's moved in a direction with the keyboard (see
/// `dock_action`).
///
/// The dock is kept while the scratchpad is hidden, unless it has
/// `remember_placement: false`. Dragging or resizing it undocks it.
pub fn dock_scratchpad(
  window: &WindowContainer,
  direction: &Direction,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let entry = state
    .scratchpads
    .by_window_id(window.id())
    .context("Window is not a scratchpad.")?
    .clone();

  let key = entry.placement_key();
  let workspace = window.workspace().context("No workspace.")?;
  let area = workspace.max_workspace_rect()?;

  // A named scratchpad is at its configured edge until the user moves
  // it (which records a placement, also without `remember_placement`).
  let configured_edge = (entry.name.is_some()
    && state.scratchpads.placement(&key).is_none())
  .then(|| configured_position(&entry, config))
  .filter(|position| *position != ScratchpadPosition::Center);

  let action =
    dock_action(state.scratchpads.dock(&key), configured_edge, direction);

  info!("Docking scratchpad ({action:?}): {window}");

  match action {
    DockAction::Undock { to } => {
      let placement = match to {
        Some(undocked) => undocked.to_rect(&area),
        None => placement_at(
          ScratchpadPosition::Center,
          &entry,
          &workspace,
          config,
        )?,
      };

      set_scratchpad_placement(window, placement, state);
      remember_scratchpad_placement(window, state)
    }
    DockAction::DockTo { edge, undocked } => {
      let undocked = match undocked {
        UndockedPlacement::Current => {
          RelativePlacement::from_rect(&window.floating_placement(), &area)
        }
        UndockedPlacement::Kept(undocked) => undocked,
      };

      let placement = placement_at(edge, &entry, &workspace, config)?;
      set_scratchpad_placement(window, placement, state);

      // Recording the placement undocks it, so it's docked afterwards.
      remember_scratchpad_placement(window, state)?;
      state.scratchpads.set_dock(key, Dock { edge, undocked });

      Ok(())
    }
  }
}

/// Moves a shown scratchpad window to the given placement.
fn set_scratchpad_placement(
  window: &WindowContainer,
  placement: Rect,
  state: &mut WmState,
) {
  window.set_floating_placement(placement);
  window.set_has_custom_floating_placement(true);
  state.pending_sync.queue_container_to_redraw(window.clone());
}

/// Gets the position a scratchpad is configured at. Scratchpad windows
/// without a config are centered.
fn configured_position(
  entry: &ScratchpadEntry,
  config: &UserConfig,
) -> ScratchpadPosition {
  entry
    .name
    .as_deref()
    .and_then(|name| config.scratchpad_config(name))
    .map_or(ScratchpadPosition::Center, |scratchpad| scratchpad.position)
}

/// Gets the placement of a scratchpad window at the given position.
///
/// At its configured position, a named scratchpad uses its configured
/// size. Otherwise, it uses that position's default size. The configured
/// margin always applies.
fn placement_at(
  position: ScratchpadPosition,
  entry: &ScratchpadEntry,
  workspace: &Workspace,
  config: &UserConfig,
) -> anyhow::Result<Rect> {
  let area = workspace.max_workspace_rect()?;

  let scratchpad_config = entry
    .name
    .as_deref()
    .and_then(|name| config.scratchpad_config(name));

  let is_configured = scratchpad_config
    .is_some_and(|scratchpad| scratchpad.position == position);

  let scale_factor = config.value.gaps.scale_with_dpi.then(|| {
    workspace
      .monitor()
      .map_or(1.0, |monitor| monitor.native_properties().scale_factor)
  });

  let (default_width, default_height) = position.default_size();
  let configured_size =
    scratchpad_config
      .filter(|_| is_configured)
      .map(|scratchpad| {
        (scratchpad.width.as_ref(), scratchpad.height.as_ref())
      });

  let (width, height) = match configured_size {
    Some((width, height)) => (
      width.unwrap_or(&default_width),
      height.unwrap_or(&default_height),
    ),
    None => (&default_width, &default_height),
  };

  let no_margin = LengthValue::from_px(0);
  let margin =
    scratchpad_config.map_or(&no_margin, |scratchpad| &scratchpad.margin);

  Ok(scratchpad_rect(
    position,
    width,
    height,
    margin,
    &area,
    scale_factor,
  ))
}

/// Records the current placement of a shown scratchpad window, after the
/// user moved or resized it (by dragging or with a command). This also
/// undocks it.
///
/// A scratchpad with `remember_placement: false` records it too, so that
/// docking knows it was moved, but it's forgotten the next time it's
/// shown (see `show_scratchpad`) and never used to place it.
///
/// Does nothing for windows that aren't floating scratchpads.
pub fn remember_scratchpad_placement(
  window: &WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let Some(entry) = state.scratchpads.by_window_id(window.id()) else {
    return Ok(());
  };

  if !matches!(window.state(), WindowState::Floating(_)) {
    return Ok(());
  }

  let key = entry.placement_key();
  state.scratchpads.undock(&key);

  let area = window
    .workspace()
    .context("No workspace.")?
    .max_workspace_rect()?;

  if let Some(placement) =
    RelativePlacement::from_rect(&window.floating_placement(), &area)
  {
    state.scratchpads.remember_placement(key, placement);
  }

  Ok(())
}

/// Puts a scratchpad back at the placement from its config, and forgets
/// the placement the user gave it.
///
/// With a name, resets that named scratchpad (whose window may not be
/// open). Otherwise, resets the scratchpad window that `subject` is.
pub fn reset_scratchpad(
  name: Option<&str>,
  subject: Option<WindowContainer>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let entry = match name {
    Some(name) => {
      if config.scratchpad_config(name).is_none() {
        anyhow::bail!("No scratchpad named '{name}' in the config.");
      }

      state.scratchpads.by_name(name).cloned()
    }
    None => Some(
      subject
        .and_then(|window| state.scratchpads.by_window_id(window.id()))
        .cloned()
        .context("Focused window is not a scratchpad.")?,
    ),
  };

  let key = match (&entry, name) {
    (Some(entry), _) => entry.placement_key(),
    (None, Some(name)) => PlacementKey::Name(name.to_string()),
    (None, None) => return Ok(()),
  };

  state.scratchpads.forget_placement(&key);
  info!("Reset placement of scratchpad: {key:?}");

  // Put a shown scratchpad back in place right away.
  let Some(entry) = entry.filter(|entry| !entry.is_stashed()) else {
    return Ok(());
  };

  let Some(window) = state
    .container_by_id(entry.window_id)
    .and_then(|container| container.as_window_container().ok())
    .filter(|window| matches!(window.state(), WindowState::Floating(_)))
  else {
    return Ok(());
  };

  let workspace = window.workspace().context("No workspace.")?;
  let placement =
    configured_placement(&entry, &window, &workspace, config)?;

  window.set_floating_placement(placement);
  state.pending_sync.queue_container_to_redraw(window);

  Ok(())
}

/// Whether a scratchpad keeps the placement the user gives it. Named
/// scratchpads can turn this off in their config; others always do.
pub fn remembers_placement(
  entry: &ScratchpadEntry,
  config: &UserConfig,
) -> bool {
  entry
    .name
    .as_deref()
    .and_then(|name| config.scratchpad_config(name))
    .is_none_or(|scratchpad| scratchpad.remember_placement)
}
