use anyhow::Context;
use tracing::{info, warn};
#[cfg(target_os = "windows")]
use wm_common::{HideMethod, ParsedConfig};
use wm_common::{WindowRuleEvent, WmEvent};
#[cfg(target_os = "windows")]
use wm_platform::NativeWindowWindowsExt;

use crate::{
  commands::{window::run_window_rules, workspace::sort_workspaces},
  traits::{CommonGetters, TilingSizeGetters, WindowGetters},
  user_config::UserConfig,
  wm::WindowManager,
  wm_state::WmState,
};

pub fn reload_config(
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  info!("Config reloaded.");

  // Keep reference to old config for comparison.
  #[cfg(target_os = "windows")]
  let old_config = config.value.clone();

  // Re-evaluate user config file and set its values in state.
  config.reload()?;

  // Re-run window rules on all active windows.
  for window in state.windows() {
    window.set_done_window_rules(Vec::new());
    run_window_rules(window, &WindowRuleEvent::Manage, state, config)?;
  }

  update_workspace_configs(state, config)?;

  update_container_gaps(state, config);

  // Update window icons setting on all workspaces.
  for workspace in state.workspaces() {
    workspace.set_window_icons_enabled(config.value.general.window_icons_enabled);
  }

  #[cfg(target_os = "windows")]
  update_window_effects(&old_config, state, config)?;

  // Ensure all windows are shown when hide method is changed.
  #[cfg(target_os = "windows")]
  if old_config.general.hide_method != config.value.general.hide_method
    && config.value.general.hide_method == HideMethod::Cloak
  {
    for window in state.windows() {
      let _ = window.native().show();
    }
  }

  // Ensure all windows are shown in taskbar when `show_all_in_taskbar` is
  // changed.
  #[cfg(target_os = "windows")]
  if old_config.general.show_all_in_taskbar
    != config.value.general.show_all_in_taskbar
    && config.value.general.show_all_in_taskbar
  {
    for window in state.windows() {
      let _ = window.native().set_taskbar_visibility(true);
    }
  }

  // Clear active binding modes.
  state.binding_modes = Vec::new();

  // Redraw full container tree.
  state
    .pending_sync
    .queue_container_to_redraw(state.root_container.clone());

  // Emit the updated config.
  state.emit_event(WmEvent::UserConfigChanged {
    config_path: config
      .path
      .to_str()
      .context("Invalid config path.")?
      .to_string(),
    config_string: config.value_str.clone(),
    parsed_config: config.value.clone(),
  });

  // Run config reload commands.
  WindowManager::run_commands(
    &config.value.general.config_reload_commands.clone(),
    state.focused_container().context("No focused container.")?,
    state,
    config,
  )?;

  Ok(())
}

/// Update configs of active workspaces.
///
/// Workspaces whose name was removed from the config are reassigned to
/// the first suitable workspace config. When
/// `general.per_monitor_workspaces` is disabled, this also applies to
/// workspaces whose name is already taken by another workspace (e.g.
/// after switching from per-monitor workspaces), since names then need
/// to be globally unique.
fn update_workspace_configs(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let workspaces = state.workspaces();
  let mut claimed_names = Vec::new();

  for workspace in &workspaces {
    let monitor = workspace.monitor().context("No monitor.")?;
    let current_name = workspace.config().name;

    // Workspaces that a workspace config is unavailable to.
    let scope = if config.per_monitor_workspaces() {
      monitor.workspaces()
    } else {
      workspaces.clone()
    };

    let is_duplicate = !config.per_monitor_workspaces()
      && claimed_names.contains(&current_name);

    let workspace_config = config
      .value
      .workspaces
      .iter()
      .find(|config| !is_duplicate && config.name == current_name)
      .or_else(|| {
        // When the workspace config is not found, the current name of the
        // workspace has been removed (or is taken). So, we reassign the
        // first suitable workspace config to the workspace.
        config
          .workspace_config_for_monitor(&monitor, &scope)
          .or_else(|| config.next_inactive_workspace_config(&scope))
      });

    match workspace_config {
      None => {
        warn!(
          "Unable to update workspace config. No available workspace configs."
        );
      }
      Some(workspace_config) => {
        if *workspace_config != workspace.config() {
          workspace.set_config(workspace_config.clone());

          sort_workspaces(&monitor, config)?;

          state.emit_event(WmEvent::WorkspaceUpdated {
            updated_workspace: workspace.to_dto()?,
          });
        }
      }
    }

    claimed_names.push(workspace.config().name);
  }

  Ok(())
}

/// Updates outer gap of workspaces and inner gaps of tiling containers.
fn update_container_gaps(state: &mut WmState, config: &UserConfig) {
  let tiling_containers = state
    .root_container
    .self_and_descendants()
    .filter_map(|container| container.as_tiling_container().ok());

  for container in tiling_containers {
    container.set_gaps_config(config.value.gaps.clone());
  }

  for workspace in state.workspaces() {
    workspace.set_gaps_config(config.value.gaps.clone());
  }
}

#[cfg(target_os = "windows")]
fn update_window_effects(
  old_config: &ParsedConfig,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focused_container =
    state.focused_container().context("No focused container.")?;

  let window_effects = &config.value.window_effects;
  let old_window_effects = &old_config.window_effects;

  // Window border effects are left at system defaults if disabled in the
  // config. However, when transitioning from colored borders to having
  // them disabled, it's best to reset to the system defaults.
  if !window_effects.focused_window.border.enabled
    && old_window_effects.focused_window.border.enabled
  {
    if let Ok(window) = focused_container.as_window_container() {
      _ = window.native().set_border_color(None);
    }
  }

  if !window_effects.other_windows.border.enabled
    && old_window_effects.other_windows.border.enabled
  {
    let unfocused_windows = state
      .windows()
      .into_iter()
      .filter(|window| window.id() != focused_container.id());

    for window in unfocused_windows {
      _ = window.native().set_border_color(None);
    }
  }

  state.pending_sync.queue_all_effects_update();

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::update_workspace_configs;
  use crate::{
    models::{Monitor, Workspace},
    user_config::UserConfig,
    wm_state::WmState,
  };

  #[test]
  fn renames_duplicate_names_when_per_monitor_is_disabled() {
    let left_1 = Workspace::mock().name("1".into()).call();
    let right_1 = Workspace::mock().name("1".into()).call();
    let left = Monitor::mock().workspaces(vec![left_1.clone()]).call();
    let right = Monitor::mock().workspaces(vec![right_1.clone()]).call();
    let mut state = WmState::mock().monitors(vec![left, right]).call();

    let per_monitor =
      UserConfig::mock_with().per_monitor_workspaces(true).call();
    update_workspace_configs(&mut state, &per_monitor).unwrap();
    assert_eq!(right_1.config().name, "1");

    let global = UserConfig::mock_with().call();
    update_workspace_configs(&mut state, &global).unwrap();
    assert_eq!(left_1.config().name, "1");
    assert_eq!(right_1.config().name, "2");
  }
}
