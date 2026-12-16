use std::time::Instant;

use anyhow::Context;
use tokio::sync::mpsc::{self};
use tracing::warn;
use uuid::Uuid;
use wm_common::{
  BindingModeConfig, HideCorner, TilingStrategy, WindowState, WmEvent,
};
use wm_platform::{
  Direction, Dispatcher, Display, NativeWindow, Point, Rect,
};
#[cfg(target_os = "windows")]
use wm_platform::{NativeWindowWindowsExt, OpacityValue};

use crate::{
  commands::{
    container::set_focused_descendant,
    general::platform_sync,
    monitor::{add_monitor, move_bounded_workspaces_to_new_monitor},
    window::{manage_window, unmanage_window},
  },
  models::{
    Container, Monitor, NativeMonitorProperties, RootContainer,
    WindowContainer, Workspace, WorkspaceTarget,
  },
  pending_sync::PendingSync,
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
};

/// Reference to a previously focused workspace.
#[derive(Clone, Debug)]
pub struct RecentWorkspace {
  /// Name of the workspace.
  pub name: String,

  /// ID of the monitor that the workspace was on. Used to resolve the
  /// workspace when `general.per_monitor_workspaces` is enabled.
  pub monitor_id: Uuid,
}

/// Result of resolving a `WorkspaceTarget`.
#[derive(Default)]
pub struct WorkspaceTargetMatch {
  /// Name of the target workspace.
  pub name: Option<String>,

  /// The target workspace if it's currently active.
  pub workspace: Option<Workspace>,

  /// Monitor to activate the target workspace on if it's inactive.
  ///
  /// If `None`, `activate_workspace` falls back to the bound monitor or
  /// the focused monitor.
  pub activation_monitor: Option<Monitor>,
}

pub struct WmState {
  /// Root node of the container tree. Monitors are the children of the
  /// root node, followed by workspaces, then split containers/windows.
  pub root_container: RootContainer,

  pub dispatcher: Dispatcher,

  pub pending_sync: PendingSync,

  /// The most recently focused workspace.
  ///
  /// Used for the `general.toggle_workspace_on_refocus` option on
  /// workspace focus.
  pub recent_workspace: Option<RecentWorkspace>,

  /// The previously focused window that had focus effects applied.
  ///
  /// Used to efficiently update window effects by only removing focus
  /// effects from the previous window rather than all windows when focus
  /// changes.
  pub prev_effects_window: Option<WindowContainer>,

  /// Time since a previously focused window was unmanaged or minimized.
  ///
  /// Used to decide whether to override incoming focus events.
  pub unmanaged_or_minimized_timestamp: Option<Instant>,

  /// Configs of currently enabled binding modes.
  pub binding_modes: Vec<BindingModeConfig>,

  /// Windows that the WM should ignore. Windows can be added via the
  /// `ignore` command.
  pub ignored_windows: Vec<NativeWindow>,

  /// Whether the WM is paused.
  pub is_paused: bool,

  /// Whether the OS focused window is the same as the WM focused window.
  pub is_focus_synced: bool,

  /// Whether the initial state has been populated.
  has_initialized: bool,

  /// Sender for emitting WM-related events.
  event_tx: mpsc::UnboundedSender<WmEvent>,

  /// Sender for gracefully shutting down the WM.
  exit_tx: mpsc::UnboundedSender<()>,
}

impl WmState {
  pub fn new(
    dispatcher: Dispatcher,
    event_tx: mpsc::UnboundedSender<WmEvent>,
    exit_tx: mpsc::UnboundedSender<()>,
  ) -> Self {
    Self {
      root_container: RootContainer::new(),
      dispatcher,
      pending_sync: PendingSync::default(),
      prev_effects_window: None,
      recent_workspace: None,
      unmanaged_or_minimized_timestamp: None,
      binding_modes: Vec::new(),
      ignored_windows: Vec::new(),
      is_paused: false,
      is_focus_synced: false,
      has_initialized: false,
      event_tx,
      exit_tx,
    }
  }

  /// Populates the initial WM state by creating containers for all
  /// existing windows and monitors.
  pub fn populate(
    &mut self,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    // Get the originally focused window when the WM was started.
    let focused_window = self.dispatcher.focused_window().ok();

    // Create a monitor, and consequently a workspace, for each detected
    // native monitor.
    for native_display in self.dispatcher.sorted_displays()? {
      if let Ok(native_properties) =
        NativeMonitorProperties::try_from(&native_display)
      {
        let monitor =
          add_monitor(native_display, native_properties, self)?;
        move_bounded_workspaces_to_new_monitor(&monitor, self, config)?;
      }
    }

    // Manage windows in reverse z-order (bottom to top). This helps to
    // preserve the original stacking order.
    for native_window in
      self.dispatcher.visible_windows()?.into_iter().rev()
    {
      let nearest_workspace = self
        .nearest_monitor(&native_window)
        .and_then(|m| m.displayed_workspace());

      if let Some(workspace) = nearest_workspace {
        manage_window(
          native_window,
          Some(workspace.into()),
          self,
          config,
        )?;
      }
    }

    let container_to_focus = focused_window
      .and_then(|focused_window| {
        self.window_from_native(&focused_window).map(Into::into)
      })
      .or_else(|| self.windows().pop().map(Into::into))
      .or_else(|| self.workspaces().pop().map(Into::into))
      .context("Failed to get container to focus.")?;

    set_focused_descendant(&container_to_focus, None);
    self.is_focus_synced = true;

    self
      .pending_sync
      .queue_focus_change()
      .queue_all_effects_update();

    for workspace in self.workspaces() {
      self.pending_sync.queue_workspace_to_reorder(workspace);
    }

    platform_sync(self, config)?;
    self.has_initialized = true;

    Ok(())
  }

  pub fn monitors(&self) -> Vec<Monitor> {
    self.root_container.monitors()
  }

  pub fn workspaces(&self) -> Vec<Workspace> {
    self
      .monitors()
      .iter()
      .flat_map(Monitor::workspaces)
      .collect()
  }

  /// Gets workspaces sorted by their position in the user config.
  ///
  /// When `general.per_monitor_workspaces` is enabled, workspaces are
  /// grouped by monitor first, since names repeat across monitors.
  pub fn sorted_workspaces(&self, config: &UserConfig) -> Vec<Workspace> {
    let mut workspaces = self.workspaces();

    if config.per_monitor_workspaces() {
      workspaces.sort_by_key(|workspace| {
        (
          workspace.monitor().map(|monitor| monitor.index()),
          config.workspace_config_index(&workspace.config().name),
        )
      });
    } else {
      config.sort_workspaces(&mut workspaces);
    }

    workspaces
  }

  pub fn windows(&self) -> Vec<WindowContainer> {
    self
      .root_container
      .descendants()
      .filter_map(|container| container.try_into().ok())
      .collect()
  }

  /// Gets the monitor that encompasses the largest portion of a given
  /// window.
  ///
  /// Defaults to the first monitor if the nearest monitor is invalid.
  pub fn nearest_monitor(
    &self,
    native_window: &NativeWindow,
  ) -> Option<Monitor> {
    self
      .monitor_from_native(
        &self.dispatcher.nearest_display(native_window).ok()?,
      )
      .or(self.monitors().first().cloned())
  }

  /// Gets monitor that corresponds to the given `Display`.
  pub fn monitor_from_native(
    &self,
    native_display: &Display,
  ) -> Option<Monitor> {
    self
      .monitors()
      .into_iter()
      .find(|monitor| monitor.native() == *native_display)
  }

  /// Gets the closest monitor in a given direction.
  ///
  /// Uses i3wm's algorithm for finding best guess.
  pub fn monitor_in_direction(
    &self,
    origin_monitor: &Monitor,
    direction: &Direction,
  ) -> anyhow::Result<Option<Monitor>> {
    let origin_rect = origin_monitor.native_properties().bounds;

    // Create a tuple of monitors and their rect.
    let monitors_with_rect = self
      .monitors()
      .into_iter()
      .map(|monitor| {
        let rect = monitor.native_properties().bounds;
        anyhow::Ok((monitor, rect))
      })
      .try_collect::<Vec<_>>()?;

    let closest_monitor = monitors_with_rect
      .into_iter()
      .filter(|(_, rect)| match direction {
        Direction::Right => {
          rect.x() > origin_rect.x() && rect.y_overlap(&origin_rect) > 0
        }
        Direction::Left => {
          rect.x() < origin_rect.x() && rect.y_overlap(&origin_rect) > 0
        }
        Direction::Down => {
          rect.y() > origin_rect.y() && rect.x_overlap(&origin_rect) > 0
        }
        Direction::Up => {
          rect.y() < origin_rect.y() && rect.x_overlap(&origin_rect) > 0
        }
      })
      .min_by(|(_, rect_a), (_, rect_b)| match direction {
        Direction::Right => rect_a.x().cmp(&rect_b.x()),
        Direction::Left => rect_b.x().cmp(&rect_a.x()),
        Direction::Down => rect_a.y().cmp(&rect_b.y()),
        Direction::Up => rect_b.y().cmp(&rect_a.y()),
      })
      .map(|(monitor, _)| monitor);

    Ok(closest_monitor)
  }

  /// Determines the preferred hide corner for each monitor. Used for
  /// [`HideMethod::PlaceInCorner`].
  ///
  /// The corner is chosen by simulating a 400x400 window frame in the
  /// bottom-left and bottom-right of the monitor's working area, then
  /// picking the side that overlaps the least with other monitors'
  /// working areas (ties favor bottom-right).
  pub fn monitors_by_hide_corner(&self) -> Vec<(Monitor, HideCorner)> {
    const TEST_FRAME_SIZE: i32 = 400;
    const VISIBLE_SLIVER: i32 = 1;

    let monitors = self.monitors();
    let working_areas = monitors
      .iter()
      .map(|monitor| monitor.native_properties().working_area)
      .collect::<Vec<_>>();

    monitors
      .into_iter()
      .enumerate()
      .map(|(idx, monitor)| {
        let monitor_rect = &working_areas[idx];
        let test_frame_y = monitor_rect.bottom - TEST_FRAME_SIZE;

        let left_test_frame = Rect::from_xy(
          monitor_rect.left - TEST_FRAME_SIZE + VISIBLE_SLIVER,
          test_frame_y,
          TEST_FRAME_SIZE,
          TEST_FRAME_SIZE,
        );

        let right_test_frame = Rect::from_xy(
          monitor_rect.right - VISIBLE_SLIVER,
          test_frame_y,
          TEST_FRAME_SIZE,
          TEST_FRAME_SIZE,
        );

        let overlap_area = |test_frame: &Rect| -> i32 {
          working_areas
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, rect)| test_frame.intersection_area(rect))
            .sum()
        };

        let left_overlap = overlap_area(&left_test_frame);
        let right_overlap = overlap_area(&right_test_frame);

        let corner = if left_overlap < right_overlap {
          HideCorner::BottomLeft
        } else {
          HideCorner::BottomRight
        };

        (monitor, corner)
      })
      .collect()
  }

  /// Gets window that corresponds to the given `NativeWindow`.
  pub fn window_from_native(
    &self,
    native_window: &NativeWindow,
  ) -> Option<WindowContainer> {
    self
      .windows()
      .into_iter()
      .find(|window| &*window.native() == native_window)
  }

  /// Gets the first workspace with the given name across all monitors.
  ///
  /// When `general.per_monitor_workspaces` is enabled, multiple
  /// workspaces can share a name, so prefer
  /// `workspace_by_name_in_scope` instead.
  pub fn workspace_by_name(
    &self,
    workspace_name: &str,
  ) -> Option<Workspace> {
    self
      .workspaces()
      .into_iter()
      .find(|workspace| workspace.config().name == workspace_name)
  }

  /// Gets a workspace by name, scoped to the given monitor when
  /// `general.per_monitor_workspaces` is enabled. Otherwise, searches
  /// across all monitors.
  pub fn workspace_by_name_in_scope(
    &self,
    workspace_name: &str,
    monitor: &Monitor,
    config: &UserConfig,
  ) -> Option<Workspace> {
    if config.per_monitor_workspaces() {
      monitor
        .workspaces()
        .into_iter()
        .find(|workspace| workspace.config().name == workspace_name)
    } else {
      self.workspace_by_name(workspace_name)
    }
  }

  /// Creates a `WorkspaceTargetMatch` for a workspace name that is
  /// resolved relative to the given monitor.
  fn workspace_match_by_name(
    &self,
    name: String,
    monitor: &Monitor,
    config: &UserConfig,
  ) -> WorkspaceTargetMatch {
    WorkspaceTargetMatch {
      workspace: self.workspace_by_name_in_scope(&name, monitor, config),
      name: Some(name),
      activation_monitor: config
        .per_monitor_workspaces()
        .then(|| monitor.clone()),
    }
  }

  /// Creates a `WorkspaceTargetMatch` for an already active workspace.
  fn workspace_match(
    workspace: Option<&Workspace>,
  ) -> WorkspaceTargetMatch {
    WorkspaceTargetMatch {
      name: workspace.map(|workspace| workspace.config().name),
      workspace: workspace.cloned(),
      activation_monitor: None,
    }
  }

  /// Creates a `WorkspaceTargetMatch` for the most recently focused
  /// workspace.
  ///
  /// Falls back to `origin_monitor` if the monitor that the recent
  /// workspace was on has since been removed.
  fn recent_workspace_match(
    &self,
    origin_monitor: &Monitor,
    config: &UserConfig,
  ) -> WorkspaceTargetMatch {
    let Some(recent) = &self.recent_workspace else {
      return WorkspaceTargetMatch::default();
    };

    let monitor = self
      .monitors()
      .into_iter()
      .find(|monitor| monitor.id() == recent.monitor_id)
      .unwrap_or_else(|| origin_monitor.clone());

    self.workspace_match_by_name(recent.name.clone(), &monitor, config)
  }

  /// Gets a workspace and its name by the given target.
  ///
  /// When `general.per_monitor_workspaces` is enabled, name-based targets
  /// are resolved on the monitor of `origin_workspace`.
  #[allow(clippy::too_many_lines)]
  pub fn workspace_by_target(
    &self,
    origin_workspace: &Workspace,
    target: WorkspaceTarget,
    config: &UserConfig,
  ) -> anyhow::Result<WorkspaceTargetMatch> {
    let origin_monitor = origin_workspace
      .monitor()
      .context("Workspace has no parent monitor.")?;

    // Toggle to the recent workspace if the target is already focused.
    let refocus_match = || {
      if config.value.general.toggle_workspace_on_refocus {
        self.recent_workspace_match(&origin_monitor, config)
      } else {
        WorkspaceTargetMatch::default()
      }
    };

    let target_match = match target {
      WorkspaceTarget::Name(name) => {
        if origin_workspace.config().name == name {
          refocus_match()
        } else {
          self.workspace_match_by_name(name, &origin_monitor, config)
        }
      }
      WorkspaceTarget::Workspace(workspace) => {
        if workspace.id() == origin_workspace.id() {
          refocus_match()
        } else {
          Self::workspace_match(Some(&workspace))
        }
      }
      WorkspaceTarget::Recent => {
        self.recent_workspace_match(&origin_monitor, config)
      }
      WorkspaceTarget::NextActive => {
        let active_workspaces = self.sorted_workspaces(config);
        let origin_index = active_workspaces
          .iter()
          .position(|workspace| workspace.id() == origin_workspace.id())
          .context("Failed to get index of given workspace.")?;

        Self::workspace_match(
          active_workspaces
            .get(origin_index + 1)
            .or_else(|| active_workspaces.first()),
        )
      }
      WorkspaceTarget::PreviousActive => {
        let active_workspaces = self.sorted_workspaces(config);
        let origin_index = active_workspaces
          .iter()
          .position(|workspace| workspace.id() == origin_workspace.id())
          .context("Failed to get index of given workspace.")?;

        Self::workspace_match(
          active_workspaces.get(
            origin_index
              .checked_sub(1)
              .unwrap_or(active_workspaces.len() - 1),
          ),
        )
      }
      WorkspaceTarget::NextActiveInMonitor => {
        let mut workspace_in_monitor = origin_monitor.workspaces();
        config.sort_workspaces(&mut workspace_in_monitor);

        let origin_index = workspace_in_monitor
          .iter()
          .position(|workspace| workspace.id() == origin_workspace.id())
          .context("Failed to get index of give workspace")?;

        Self::workspace_match(
          workspace_in_monitor
            .get(origin_index + 1)
            .or_else(|| workspace_in_monitor.first()),
        )
      }
      WorkspaceTarget::PreviousActiveInMonitor => {
        let mut workspace_in_monitor = origin_monitor.workspaces();
        config.sort_workspaces(&mut workspace_in_monitor);

        let origin_index = workspace_in_monitor
          .iter()
          .position(|workspace| workspace.id() == origin_workspace.id())
          .context("Failed to get index of give workspace")?;

        Self::workspace_match(
          workspace_in_monitor.get(
            origin_index
              .checked_sub(1)
              .unwrap_or(workspace_in_monitor.len() - 1),
          ),
        )
      }
      WorkspaceTarget::Next => {
        let workspaces = &config.value.workspaces;
        let origin_name = origin_workspace.config().name;
        let origin_index = workspaces
          .iter()
          .position(|workspace| workspace.name == origin_name)
          .context("Failed to get index of given workspace.")?;

        match workspaces
          .get(origin_index + 1)
          .or_else(|| workspaces.first())
        {
          Some(next_config) => self.workspace_match_by_name(
            next_config.name.clone(),
            &origin_monitor,
            config,
          ),
          None => WorkspaceTargetMatch::default(),
        }
      }
      WorkspaceTarget::Previous => {
        let workspaces = &config.value.workspaces;
        let origin_name = origin_workspace.config().name;
        let origin_index = workspaces
          .iter()
          .position(|workspace| workspace.name == origin_name)
          .context("Failed to get index of given workspace.")?;

        match workspaces
          .get(origin_index.checked_sub(1).unwrap_or(workspaces.len() - 1))
        {
          Some(previous_config) => self.workspace_match_by_name(
            previous_config.name.clone(),
            &origin_monitor,
            config,
          ),
          None => WorkspaceTargetMatch::default(),
        }
      }
      WorkspaceTarget::Direction(direction) => {
        let target_workspace = self
          .monitor_in_direction(&origin_monitor, &direction)?
          .and_then(|monitor| monitor.displayed_workspace());

        Self::workspace_match(target_workspace.as_ref())
      }
    };

    Ok(target_match)
  }

  /// Gets windows that should be redrawn.
  ///
  /// When redrawing after a command that changes a window's type (e.g.
  /// tiling -> floating), the original detached window might still be
  /// queued for a redraw and should be filtered out.
  pub fn windows_to_redraw(&self) -> Vec<WindowContainer> {
    self
      .pending_sync
      .containers_to_redraw()
      .values()
      .flat_map(CommonGetters::self_and_descendants)
      .filter(|container| !container.is_detached())
      .filter_map(|container| container.try_into().ok())
      .collect()
  }

  /// Gets the currently focused container. This can either be a window or
  /// a workspace without any descendant windows.
  pub fn focused_container(&self) -> Option<Container> {
    self.root_container.descendant_focus_order().next()
  }

  /// Emits a WM event through an MSPC channel.
  ///
  /// Does not emit events while the WM is paused or populating initial
  /// state. This is to prevent events (e.g. workspace activation events)
  /// from being emitted via IPC server before the initial state is
  /// prepared.
  pub fn emit_event(&self, event: WmEvent) {
    if self.has_initialized
      && (!self.is_paused || matches!(event, WmEvent::PauseChanged { .. }))
    {
      if let Err(err) = self.event_tx.send(event) {
        warn!("Failed to send event: {}", err);
      }
    }
  }

  /// Starts graceful shutdown via an MSPC channel.
  pub fn emit_exit(&self) -> anyhow::Result<()> {
    self.exit_tx.send(())?;
    Ok(())
  }

  pub fn container_by_id(&self, id: Uuid) -> Option<Container> {
    self
      .root_container
      .self_and_descendants()
      .find(|container| container.id() == id)
  }

  /// Gets container to focus after the given window is unmanaged,
  /// minimized, or moved to another workspace.
  pub fn focus_target_after_removal(
    &self,
    removed_window: &WindowContainer,
  ) -> Option<Container> {
    // If the removed window is not focused, no need to change focus.
    if self.focused_container() != Some(removed_window.clone().into()) {
      return None;
    }

    // Get descendant focus order excluding the removed container.
    let workspace = removed_window.workspace()?;
    let descendant_focus_order = workspace
      .descendant_focus_order()
      .filter(|descendant| descendant.id() != removed_window.id())
      .collect::<Vec<_>>();

    // Get focus target that matches the removed window type. This applies
    // for windows that aren't in a minimized state.
    let focus_target_of_type = descendant_focus_order
      .iter()
      .filter_map(|descendant| descendant.as_window_container().ok())
      .find(|descendant| {
        matches!(
          (descendant.state(), removed_window.state()),
          (WindowState::Tiling, WindowState::Tiling)
            | (WindowState::Floating(_), WindowState::Floating(_))
            | (WindowState::Fullscreen(_), WindowState::Fullscreen(_))
        )
      })
      .map(Into::into);

    if focus_target_of_type.is_some() {
      return focus_target_of_type;
    }

    let non_minimized_focus_target = descendant_focus_order
      .iter()
      .filter_map(|descendant| descendant.as_window_container().ok())
      .find(|descendant| descendant.state() != WindowState::Minimized)
      .map(Into::into);

    non_minimized_focus_target
      .or(descendant_focus_order.first().cloned())
      .or(Some(workspace.into()))
  }

  /// Returns all containers that contain the given point.
  #[allow(clippy::unused_self)]
  pub fn containers_at_point(
    &self,
    origin_container: &Container,
    point: &Point,
  ) -> Vec<Container> {
    origin_container
      .descendants()
      .filter(|descendant| {
        descendant
          .to_rect()
          .is_ok_and(|rect| rect.contains_point(point))
      })
      .collect()
  }

  /// Returns the monitor that contains the given point.
  pub fn monitor_at_point(&self, point: &Point) -> Option<Monitor> {
    self
      .monitors()
      .iter()
      .find(|monitor| {
        monitor
          .to_rect()
          .is_ok_and(|rect| rect.contains_point(point))
      })
      .cloned()
  }

  /// Cleans up windows that are no longer alive.
  ///
  /// This addresses the "ghost window" issue where applications may
  /// terminate without sending window destroy events, leaving invalid
  /// windows in WM state.
  ///
  /// See: <https://github.com/glzr-io/glazewm/issues/1219>
  pub fn cleanup_invalid_windows(&mut self) -> anyhow::Result<()> {
    let invalid_windows = self
      .windows()
      .into_iter()
      .filter(|window| !window.native().is_valid());

    for window in invalid_windows {
      tracing::info!("Removing invalid window: {}", window);
      unmanage_window(window, self, &TilingStrategy::Equal)?;
    }

    // Prune ignored windows that are no longer valid.
    self.ignored_windows.retain(NativeWindow::is_valid);

    Ok(())
  }
}

impl Drop for WmState {
  fn drop(&mut self) {
    let managed_windows = self.windows();

    for window in &managed_windows {
      // Redraw windows to their intended positions. On macOS, this will
      // unhide windows that are on other workspaces.
      if let Ok(rect) = window.to_rect() {
        if let Err(err) = window.native().set_frame(&rect) {
          warn!("Failed to redraw window on cleanup: {:?}", err);
        }
      }

      // Reset any effects on Windows.
      #[cfg(target_os = "windows")]
      {
        if let Err(err) = window.native().show() {
          warn!("Failed to show window: {:?}", err);
        }

        let _ = window.native().set_taskbar_visibility(true);
        let _ = window.native().set_border_color(None);
        let _ = window
          .native()
          .set_transparency(&OpacityValue::from_alpha(u8::MAX));
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use crate::{
    models::{Monitor, Workspace, WorkspaceTarget},
    traits::CommonGetters,
    user_config::UserConfig,
    wm_state::WmState,
  };

  /// Two monitors, where both have a workspace named "2".
  fn setup() -> (WmState, Workspace, Workspace) {
    let left_1 = Workspace::mock().name("1".into()).call();
    let right_2 = Workspace::mock().name("2".into()).call();
    let left_2 = Workspace::mock().name("2".into()).call();

    let left = Monitor::mock()
      .workspaces(vec![left_1.clone(), left_2.clone()])
      .call();
    let right = Monitor::mock().workspaces(vec![right_2.clone()]).call();
    let state = WmState::mock().monitors(vec![right, left]).call();

    (state, left_1, left_2)
  }

  #[test]
  fn name_target_resolves_on_origin_monitor_when_per_monitor() {
    let (state, left_1, left_2) = setup();
    let config =
      UserConfig::mock_with().per_monitor_workspaces(true).call();

    let target_match = state
      .workspace_by_target(
        &left_1,
        WorkspaceTarget::Name("2".into()),
        &config,
      )
      .unwrap();

    assert_eq!(target_match.workspace.map(|w| w.id()), Some(left_2.id()));
    assert_eq!(
      target_match.activation_monitor.map(|m| m.id()),
      left_1.monitor().map(|m| m.id())
    );
  }

  #[test]
  fn name_target_resolves_globally_by_default() {
    let (state, left_1, left_2) = setup();
    let config = UserConfig::mock_with().call();

    let target_match = state
      .workspace_by_target(
        &left_1,
        WorkspaceTarget::Name("2".into()),
        &config,
      )
      .unwrap();

    // The right monitor is first in the tree, so its "2" is found first.
    assert_ne!(target_match.workspace.map(|w| w.id()), Some(left_2.id()));
    assert!(target_match.activation_monitor.is_none());
  }
}
