#[cfg(target_os = "windows")]
use std::time::Duration;

use anyhow::Context;
use uuid::Uuid;
#[cfg(target_os = "windows")]
use wm_common::{
  AccordionFocusStyle, FocusAnimationEffect, MoveAnimationConfig,
  TilingDirection, WindowEffectConfig, WindowFocusAnimationConfig,
};
use wm_common::{
  CursorJumpTrigger, DisplayState, HideCorner, HideMethod, TilingLayout,
  UniqueExt, WindowState, WmEvent,
};
#[cfg(target_os = "windows")]
use wm_platform::NativeWindowWindowsExt;
#[cfg(target_os = "windows")]
use wm_platform::{CornerStyle, OpacityValue};
use wm_platform::{Rect, WindowId, WindowZOrder};

#[cfg(target_os = "windows")]
use crate::animations::{
  focus_animation, move_animation_steps, slide_start_frame, AnimationKind,
  FocusAnimation, SlideSide,
};
use crate::{
  animations::{WindowAnimations, WorkspaceSlide},
  models::{Container, WindowContainer},
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters, WindowGetters,
  },
  user_config::UserConfig,
  wm_state::WmState,
};
#[cfg(target_os = "windows")]
use crate::{models::DirectionContainer, traits::TilingSizeGetters};

pub fn platform_sync(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focused_container =
    state.focused_container().context("No focused container.")?;

  if state.pending_sync.needs_focus_update() {
    sync_focus(&focused_container, state)?;
  }

  // Focus might have moved within an accordion, which changes where its
  // children are placed.
  if state.pending_sync.needs_focus_update()
    || !state.pending_sync.workspaces_to_reorder().is_empty()
  {
    queue_accordion_ancestors_to_redraw(&focused_container, state);
  }

  // A workspace switch is only animated by the sync that follows it.
  let workspace_slide = state.pending_workspace_slide.take();

  let instant_accordion = state
    .pending_sync
    .needs_focus_update()
    .then(|| fading_accordion_id(&focused_container, state, config))
    .flatten();

  if !state.pending_sync.containers_to_redraw().is_empty()
    || !state.pending_sync.workspaces_to_reorder().is_empty()
  {
    redraw_containers(
      &focused_container,
      workspace_slide.as_ref(),
      instant_accordion,
      state,
      config,
    )?;
  }

  #[cfg(target_os = "windows")]
  if state.pending_sync.needs_focused_effect_update() {
    if let Err(err) =
      animate_accordion_focus(&focused_container, state, config)
    {
      tracing::warn!("Failed to animate accordion focus: {err}");
    }
  }

  if state.pending_sync.needs_cursor_jump()
    && config.value.general.cursor_jump.enabled
  {
    jump_cursor(focused_container.clone(), state, config)?;
  }

  if state.pending_sync.needs_focused_effect_update()
    || state.pending_sync.needs_all_effects_update()
  {
    // Keep reference to the previous window that had focus effects
    // applied.
    let prev_effects_window = state.prev_effects_window.clone();

    if let Ok(window) = focused_container.as_window_container() {
      let has_focus_changed = prev_effects_window
        .as_ref()
        .is_none_or(|prev_window| prev_window.id() != window.id());

      apply_focused_window_effects(
        &window,
        has_focus_changed,
        state,
        config,
      );
      state.prev_effects_window = Some(window.clone());
    } else {
      state.prev_effects_window = None;
    }

    // Get windows that should have the unfocused border applied to them.
    // For the sake of performance, we only update the border of the
    // previously focused window. If the `reset_window_effects` flag is
    // passed, the unfocused border is applied to all unfocused windows.
    let unfocused_windows =
      if state.pending_sync.needs_all_effects_update() {
        state.windows()
      } else {
        prev_effects_window.into_iter().collect()
      }
      .into_iter()
      .filter(|window| window.id() != focused_container.id());

    for window in unfocused_windows {
      apply_window_effects(
        &window,
        false,
        AnimatedEffects::default(),
        &mut state.animations,
        config,
      );
    }
  }

  state.pending_sync.clear();

  Ok(())
}

fn sync_focus(
  focused_container: &Container,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let native_window = focused_container.as_window_container().ok();

  // Sets focus to the appropriate target:
  // - If the container is a window, focuses that window.
  // - If the container is a workspace, "resets" focus by focusing the
  //   desktop window.
  //
  // In either case, a `PlatformEvent::WindowFocused` event is subsequently
  // triggered.
  let result = if let Some(window) = native_window {
    tracing::info!("Setting focus to window: {window}");
    window.native().focus()
  } else {
    tracing::info!("Setting focus to the desktop window.");
    state.dispatcher.reset_focus()
  };

  if let Err(err) = result {
    tracing::warn!("Failed to set focus: {}", err);
  }

  state.emit_event(WmEvent::FocusChanged {
    focused_container: focused_container.to_dto()?,
  });

  Ok(())
}

/// Queues the children of every accordion that contains the focused
/// tiling window for redraw.
///
/// The focused child of an accordion is inset from its siblings, so its
/// siblings need to be repositioned when focus moves between them.
fn queue_accordion_ancestors_to_redraw(
  focused_container: &Container,
  state: &mut WmState,
) {
  if !focused_container.is_tiling_window() {
    return;
  }

  let accordions = focused_container
    .ancestors()
    .filter_map(|ancestor| ancestor.as_direction_container().ok())
    .filter(|ancestor| ancestor.tiling_layout() == TilingLayout::Accordion)
    .collect::<Vec<_>>();

  for accordion in accordions {
    state
      .pending_sync
      .queue_containers_to_redraw(accordion.tiling_children());
  }
}

/// A focus switch between two windows of the same accordion.
#[cfg(target_os = "windows")]
struct AccordionSwitch {
  /// The accordion that both windows are in.
  accordion: DirectionContainer,

  /// Whether the newly focused window comes after the previously focused
  /// one, in which case it was peeking out on the far side.
  is_forward: bool,
}

/// Gets the accordion switch that focusing `window` makes, or `None` if
/// focus didn't move to it from a sibling in the same accordion.
#[cfg(target_os = "windows")]
fn accordion_switch(
  window: &impl CommonGetters,
  prev_window: Option<&WindowContainer>,
) -> Option<AccordionSwitch> {
  let prev_window = prev_window?;

  if prev_window.id() == window.id() {
    return None;
  }

  let accordion = window
    .direction_container()
    .filter(|parent| parent.tiling_layout() == TilingLayout::Accordion)?;

  let sibling_index = |id| {
    accordion
      .tiling_children()
      .position(|child| child.id() == id)
  };

  let index = sibling_index(window.id())?;
  let prev_index = sibling_index(prev_window.id())?;

  Some(AccordionSwitch {
    accordion,
    is_forward: index > prev_index,
  })
}

/// Gets the ID of the accordion that focus just moved within, if its
/// newly focused window fades in (`accordion_focus` with `style: fade`).
///
/// The windows of that accordion are repositioned instantly instead of
/// sliding, so that the switch doesn't move anything around.
#[cfg(target_os = "windows")]
fn fading_accordion_id(
  focused_container: &Container,
  state: &WmState,
  config: &UserConfig,
) -> Option<Uuid> {
  let accordion_config = &config.value.animations.accordion_focus;

  if !accordion_config.enabled
    || accordion_config.style != AccordionFocusStyle::Fade
  {
    return None;
  }

  let window = focused_container.as_window_container().ok()?;

  accordion_switch(&window, state.prev_effects_window.as_ref())
    .map(|switch| switch.accordion.id())
}

/// Gets the ID of the accordion that focus just moved within, if its
/// newly focused window fades in. Animations are exclusive to Windows.
#[cfg(not(target_os = "windows"))]
fn fading_accordion_id(
  _focused_container: &Container,
  _state: &WmState,
  _config: &UserConfig,
) -> Option<Uuid> {
  None
}

/// Slides a window that gained focus within an accordion into place from
/// the side that it was peeking out on (`style: slide`).
///
/// Focusing the other window of a two-window accordion only changes which
/// window is on top, so the switch would otherwise have no motion. Skipped
/// if focus didn't come from a sibling, or if the window is already
/// moving (e.g. because its siblings shifted around it).
#[cfg(target_os = "windows")]
fn animate_accordion_focus(
  focused_container: &Container,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let move_config = &config.value.animations.accordion_focus;

  let Container::TilingWindow(window) = focused_container else {
    return Ok(());
  };

  if !move_config.enabled
    || move_config.style != AccordionFocusStyle::Slide
    || !matches!(window.display_state(), DisplayState::Shown)
    || state
      .animations
      .is_animating(window.native().id(), AnimationKind::Move)
  {
    return Ok(());
  }

  let Some(AccordionSwitch {
    accordion,
    is_forward,
  }) = accordion_switch(window, state.prev_effects_window.as_ref())
  else {
    return Ok(());
  };

  // Windows after the previously focused one peek out on the far side.
  let sign = if is_forward { 1 } else { -1 };
  let tiling_direction = accordion.tiling_direction();
  let offset = sign * window.accordion_padding(&tiling_direction)?;

  let (dx, dy) = match tiling_direction {
    TilingDirection::Horizontal => (offset, 0),
    TilingDirection::Vertical => (0, offset),
  };

  // The window's target frame, computed like in `reposition_window`.
  // Reading it back from the window instead could still return its old
  // position, since windows are positioned asynchronously.
  let to = window
    .to_rect()?
    .apply_delta(&window.total_border_delta()?, None);
  let from =
    Rect::from_xy(to.x() + dx, to.y() + dy, to.width(), to.height());

  state.animations.start(
    window.native().id(),
    AnimationKind::Move,
    Duration::from_millis(u64::from(move_config.duration_ms)),
    move_config.easing,
    move_animation_steps(
      window.native().clone(),
      from,
      to,
      false,
      Duration::ZERO,
      false,
    ),
  );

  Ok(())
}

/// Gets whether a window is always shown above all other windows.
fn is_shown_on_top(window: &WindowContainer) -> bool {
  match window.state() {
    WindowState::Floating(config) => config.shown_on_top,
    WindowState::Fullscreen(config) => config.shown_on_top,
    _ => false,
  }
}

/// Finds windows that should be brought to the top of their workspace's
/// z-order, with the z-order to give each.
///
/// Windows are brought to front if they match the focused window's state
/// (floating/tiling) and any of these conditions are met:
///  * Focus has changed to a different window.
///  * Focused window's state has changed (e.g. tiling -> floating).
///  * Focused window has moved to a different workspace.
///
/// Returns the windows of each workspace in focus order (most recently
/// focused first), each placed right after the one before it: windows
/// that overlap (e.g. in an accordion) keep the order they were last
/// focused in. Applied in this order, no window is ever placed above one
/// that ends up above it, so nothing flashes on top in between.
fn windows_to_bring_to_front(
  focused_container: &Container,
  state: &WmState,
) -> anyhow::Result<Vec<(WindowContainer, WindowZOrder)>> {
  let focused_workspace =
    focused_container.workspace().context("No workspace.")?;

  // Add focused workspace if there's been a focus change.
  let workspaces_to_reorder = state
    .pending_sync
    .workspaces_to_reorder()
    .iter()
    .chain(
      state
        .pending_sync
        .needs_focus_update()
        .then_some(&focused_workspace),
    )
    .unique_by(|workspace| workspace.id());

  // Bring forward windows that match the focused state. Only do this for
  // tiling/floating windows.
  let windows_to_bring_to_front = workspaces_to_reorder
    .flat_map(|workspace| {
      let focused_descendant = workspace
        .descendant_focus_order()
        .next()
        .and_then(|container| container.as_window_container().ok());

      let Some(focused_descendant) = focused_descendant else {
        return vec![];
      };

      // Any window missing from the focus order goes last.
      let windows = workspace
        .descendant_focus_order()
        .chain(workspace.descendants())
        .unique_by(CommonGetters::id)
        .filter_map(|descendant| descendant.as_window_container().ok())
        .filter(|window| {
          let is_floating_or_tiling = matches!(
            window.state(),
            WindowState::Floating(_) | WindowState::Tiling
          );

          is_floating_or_tiling
            && window.state().is_same_state(&focused_descendant.state())
        });

      let windows = windows.collect::<Vec<_>>();
      let z_orders = stacked_z_orders(
        windows
          .iter()
          .map(|window| (window.native().id(), is_shown_on_top(window))),
      );

      windows.into_iter().zip(z_orders).collect::<Vec<_>>()
    })
    .collect::<Vec<_>>();

  Ok(windows_to_bring_to_front)
}

/// Gets the z-orders that stack windows in the given order, from the
/// top: the first goes above all other windows that aren't shown on top,
/// and each next one right after the one before it.
///
/// Takes each window's ID and whether it's shown on top. Windows shown on
/// top are never placed after, as a window placed after one of them would
/// become topmost too.
fn stacked_z_orders(
  windows: impl IntoIterator<Item = (WindowId, bool)>,
) -> Vec<WindowZOrder> {
  let mut previous = None;

  windows
    .into_iter()
    .map(|(id, is_shown_on_top)| {
      let z_order =
        previous.map_or(WindowZOrder::Normal, WindowZOrder::AfterWindow);

      if !is_shown_on_top {
        previous = Some(id);
      }

      z_order
    })
    .collect()
}

#[allow(clippy::too_many_lines)]
fn redraw_containers(
  focused_container: &Container,
  workspace_slide: Option<&WorkspaceSlide>,
  instant_accordion: Option<Uuid>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let windows_to_redraw = state.windows_to_redraw();
  let front_z_orders =
    windows_to_bring_to_front(focused_container, state)?;

  // Gets the z-order of a window: above all others if it's shown on top,
  // else its place among the windows brought to front, if it's one.
  let z_order_of = |window: &WindowContainer| {
    if is_shown_on_top(window) {
      return Some(WindowZOrder::TopMost);
    }

    front_z_orders
      .iter()
      .find(|(front_window, _)| front_window.id() == window.id())
      .map(|(_, z_order)| z_order.clone())
  };

  // Restack the windows brought to front first, most recently focused
  // first (see `windows_to_bring_to_front`). Redrawn windows get the same
  // z-order again with their position below, which leaves it unchanged.
  //
  // NOTE: macOS doesn't have a robust public API for setting the z-order
  // of a window. See `NativeWindow::raise` for more details.
  #[cfg(target_os = "windows")]
  for (window, _) in &front_z_orders {
    if let Some(z_order) = z_order_of(window) {
      tracing::info!("Updating window z-order: {window}");

      if let Err(err) = window.native().set_z_order(&z_order) {
        tracing::warn!("Failed to set window z-order: {}", err);
      }
    }
  }

  let windows_to_update = {
    let mut windows = windows_to_redraw
      .iter()
      .unique_by(|window| window.id())
      .collect::<Vec<_>>();

    let descendant_focus_order = state
      .root_container
      .descendant_focus_order()
      .collect::<Vec<_>>();

    // Sort the windows to update by their focus order. The most recently
    // focused window will be updated first.
    // TODO: To reduce flicker, redraw windows that will be shown first,
    // then redraw the ones to be hidden last.
    windows.sort_by_key(|window| {
      descendant_focus_order
        .iter()
        .position(|order| order.id() == window.id())
    });

    windows
  };

  // Get monitors by their optimal hide corner.
  let monitors_by_hide_corner = state.monitors_by_hide_corner();

  for window in windows_to_update.iter().rev() {
    let workspace =
      window.workspace().context("Window has no workspace.")?;

    let monitor = window.monitor().context("No monitor.")?;
    let hide_corner = monitors_by_hide_corner
      .iter()
      .find(|(m, _)| m.id() == monitor.id())
      .map(|(_, hide_corner)| hide_corner)
      .context("Monitor not found in hide corner map.")?;

    let z_order = z_order_of(window).unwrap_or(WindowZOrder::Normal);

    // Transition display state depending on whether window will be
    // shown or hidden.
    window.set_display_state(
      match (window.display_state(), workspace.is_displayed()) {
        (DisplayState::Hidden | DisplayState::Hiding, true) => {
          DisplayState::Showing
        }
        (DisplayState::Shown | DisplayState::Showing, false) => {
          DisplayState::Hiding
        }
        _ => window.display_state(),
      },
    );

    let is_visible = matches!(
      window.display_state(),
      DisplayState::Showing | DisplayState::Shown
    );

    // Only windows that were hidden until this switch slide in.
    let slide_in = workspace_slide.filter(|slide| {
      slide.workspace_id == workspace.id()
        && window.display_state() == DisplayState::Showing
    });

    let move_hint = if let Some(slide) = slide_in {
      MoveHint::SlideIn(slide)
    } else if instant_accordion.is_some_and(|accordion_id| {
      window
        .ancestors()
        .any(|ancestor| ancestor.id() == accordion_id)
    }) {
      MoveHint::Instant
    } else {
      MoveHint::Default
    };

    if let Err(err) = reposition_window(
      window,
      *hide_corner,
      &z_order,
      is_visible,
      move_hint,
      &mut state.animations,
      config,
    ) {
      tracing::warn!("Failed to set window position: {}", err);
    }

    // Whether the window is either transitioning to or from fullscreen.
    // TODO: This check can be improved since `prev_state` can be
    // fullscreen without it needing to be marked as not fullscreen.
    #[cfg(target_os = "windows")]
    {
      let is_transitioning_fullscreen =
        match (window.prev_state(), window.state()) {
          (Some(_), WindowState::Fullscreen(s)) if !s.maximized => true,
          (Some(WindowState::Fullscreen(_)), _) => true,
          _ => false,
        };

      if is_transitioning_fullscreen {
        if let Err(err) = window.native().mark_fullscreen(matches!(
          window.state(),
          WindowState::Fullscreen(_)
        )) {
          tracing::warn!("Failed to mark window as fullscreen: {}", err);
        }
      }
    }

    // Skip setting taskbar visibility if the window is hidden (has no
    // effect). Since cloaked windows are normally always visible in the
    // taskbar, we only need to set visibility if `show_all_in_taskbar` is
    // `false`.
    #[cfg(target_os = "windows")]
    if config.value.general.hide_method == HideMethod::Cloak
      && !config.value.general.show_all_in_taskbar
      && matches!(
        window.display_state(),
        DisplayState::Showing | DisplayState::Hiding
      )
    {
      if let Err(err) = window.native().set_taskbar_visibility(is_visible)
      {
        tracing::warn!("Failed to set taskbar visibility: {}", err);
      }
    }
  }

  Ok(())
}

#[allow(clippy::too_many_lines)]
fn reposition_window(
  window: &WindowContainer,
  hide_corner: HideCorner,
  // LINT: `z_order` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  z_order: &WindowZOrder,
  is_visible: bool,
  // LINT: `move_hint` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  move_hint: MoveHint<'_>,
  // LINT: `animations` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  animations: &mut WindowAnimations,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let rect = window
    .to_rect()?
    .apply_delta(&window.total_border_delta()?, None);

  // A redraw that doesn't change where the window goes (e.g. once the OS
  // confirms focus that the WM set) leaves an ongoing move animation
  // running, so that it isn't cut short. Any other ongoing move animation
  // would fight the new position, so it's cancelled.
  #[cfg(target_os = "windows")]
  let is_moving_to_rect = is_visible
    && animations.is_animating_to(
      window.native().id(),
      AnimationKind::Move,
      &rect,
    );

  #[cfg(target_os = "windows")]
  if !is_moving_to_rect {
    animations.cancel(window.native().id(), AnimationKind::Move);
  }

  // For `HideMethod::PlaceInCorner`, we need to reposition hidden windows
  // to the corner of the monitor.
  if config.value.general.hide_method == HideMethod::PlaceInCorner
    && !is_visible
  {
    const VISIBLE_SLIVER: i32 = 1;

    let monitor_rect = window
      .monitor()
      .context("No monitor.")?
      .native_properties()
      .working_area;

    let frame = window.native_properties().frame;

    let position_y = monitor_rect.bottom - VISIBLE_SLIVER;
    let position_x = match hide_corner {
      HideCorner::BottomLeft => {
        monitor_rect.left + VISIBLE_SLIVER - frame.width()
      }
      HideCorner::BottomRight => monitor_rect.right - VISIBLE_SLIVER,
    };

    // Even though the window size is unchanged, `NativeWindow::set_frame`
    // is used instead of `NativeWindow::reposition` because the latter
    // resulted in occasional incorrect positionings on macOS.
    window.native().set_frame(&Rect::from_xy(
      position_x,
      position_y,
      frame.width(),
      frame.height(),
    ))?;

    return Ok(());
  }

  if window.active_drag().is_some() {
    window.native().resize(rect.width(), rect.height())?;
  } else {
    #[cfg(target_os = "macos")]
    window.native().set_frame(&rect)?;

    #[cfg(target_os = "windows")]
    {
      use wm_platform::{
        SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE,
        WS_MAXIMIZEBOX,
      };

      // Restore window if it's minimized/maximized and shouldn't be. This
      // is needed to be able to move and resize it.
      let should_restore = match &window.state() {
        // Need to restore window if transitioning from maximized
        // fullscreen to non-maximized fullscreen.
        WindowState::Fullscreen(fullscreen) => {
          !fullscreen.maximized && window.native().is_maximized()?
        }
        // No need to restore window if it'll be minimized. Transitioning
        // from maximized to minimized works without having to
        // restore.
        WindowState::Minimized => false,
        _ => {
          window.native().is_minimized()?
            || window.native().is_maximized()?
        }
      };

      if should_restore {
        // Restoring to position has the same effect as `ShowWindow` with
        // `SW_RESTORE`, but doesn't cause a flicker.
        window.native().restore(Some(&rect))?;
      }

      // Whether the window stays hidden while its move animation waits.
      let mut stays_cloaked = false;

      let mut swp_flags = SWP_NOACTIVATE
        | SWP_NOCOPYBITS
        | SWP_NOSENDCHANGING
        | SWP_ASYNCWINDOWPOS;

      match &window.state() {
        WindowState::Minimized => {
          if !window.native().is_minimized()? {
            window.native().minimize()?;
          }
        }
        WindowState::Fullscreen(fullscreen)
          if fullscreen.maximized
            && window.native().has_window_style(WS_MAXIMIZEBOX) =>
        {
          if !window.native().is_maximized()? {
            window.native().maximize()?;
          }

          window.native().set_window_pos(z_order, &rect, swp_flags)?;
        }
        // Already moving to the target, so only its z-order is updated. A
        // window still waiting to slide in stays hidden until it starts.
        _ if is_moving_to_rect => {
          stays_cloaked = animations
            .is_waiting(window.native().id(), AnimationKind::Move);

          window.native().set_window_pos(
            z_order,
            &rect,
            swp_flags | SWP_NOMOVE | SWP_NOSIZE,
          )?;
        }
        _ => {
          swp_flags |= SWP_FRAMECHANGED;

          // When animated, the window starts from where it currently is
          // (resized in place to its target size, unless the size is
          // animated too), and then moves to its target frame.
          let move_start = move_animation_start(
            window,
            &rect,
            should_restore,
            move_hint,
            config,
          );

          window.native().set_window_pos(
            z_order,
            move_start.as_ref().map_or(&rect, |start| &start.from),
            swp_flags,
          )?;

          if let Some(move_start) = move_start {
            let move_config = move_start.config;

            // A window that waits before moving (e.g. a staggered slide)
            // stays hidden until it starts.
            stays_cloaked = !move_start.delay.is_zero()
              && config.value.general.hide_method == HideMethod::Cloak;

            animations.start(
              window.native().id(),
              AnimationKind::Move,
              Duration::from_millis(u64::from(move_config.duration_ms)),
              move_config.easing,
              move_animation_steps(
                window.native().clone(),
                move_start.from,
                rect.clone(),
                move_start.animate_size,
                move_start.delay,
                stays_cloaked,
              ),
            );
          } else if window.has_pending_dpi_adjustment() {
            // When there's a mismatch between the DPI of the monitor and
            // the window, the window might be sized incorrectly after the
            // first move. If we set the position twice, inconsistencies
            // after the first move are resolved.
            window.native().set_window_pos(z_order, &rect, swp_flags)?;

            // The adjustment only applies to this move. Left set, it would
            // keep later moves of the window from being animated.
            window.set_has_pending_dpi_adjustment(false);
          }
        }
      }

      // Set visibility based on the hide method.
      if config.value.general.hide_method == HideMethod::Cloak {
        // A window waiting to slide in is still cloaked from being hidden,
        // and its animation uncloaks it once it starts. Cloaking it here
        // could land after that and hide it again.
        if !stays_cloaked {
          window.native().set_cloaked(!is_visible)?;
        }
      } else if is_visible {
        window.native().show()?;
      } else {
        window.native().hide()?;
      }
    }
  }

  Ok(())
}

/// How a window being repositioned should move, beyond the default.
// LINT: Move animations are only used on Windows.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
enum MoveHint<'a> {
  /// Animated by `window_move` or `fullscreen` if enabled.
  Default,

  /// Slides in as part of a workspace switch (`workspace_switch`).
  SlideIn(&'a WorkspaceSlide),

  /// Positioned instantly, without a move animation.
  Instant,
}

/// Where a window's move animation starts.
#[cfg(target_os = "windows")]
#[derive(Debug)]
struct MoveAnimationStart {
  /// Outer frame to start from.
  from: Rect,

  /// Whether the size is animated along with the position.
  animate_size: bool,

  /// Config of the animation (duration and easing).
  config: MoveAnimationConfig,

  /// How long the window waits at `from` before it starts moving.
  delay: Duration,
}

/// Gets where a window's move animation should start, or `None` if the
/// move shouldn't be animated.
///
/// Only the position is animated (`window_move`), except when the window
/// enters or leaves fullscreen (`fullscreen`), where growing and shrinking
/// is the point of the animation. `move_hint` can make windows of a newly
/// displayed workspace slide in (`workspace_switch`), or skip animating.
#[cfg(target_os = "windows")]
fn move_animation_start(
  window: &WindowContainer,
  target: &Rect,
  should_restore: bool,
  move_hint: MoveHint,
  config: &UserConfig,
) -> Option<MoveAnimationStart> {
  let animations_config = &config.value.animations;

  // Windows being restored, dragged or moved between monitors with
  // different DPIs are positioned right away.
  let is_positionable = !should_restore
    && window.active_drag().is_none()
    && !window.has_pending_dpi_adjustment();

  match move_hint {
    MoveHint::Instant => return None,
    MoveHint::SlideIn(workspace_slide) => {
      return is_positionable
        .then(|| slide_in_start(window, target, workspace_slide, config))
        .flatten();
    }
    MoveHint::Default => {}
  }

  let is_fullscreen = matches!(
    window.state(),
    WindowState::Fullscreen(fullscreen) if !fullscreen.maximized
  );

  // `prev_state` can stay fullscreen long after the window left
  // fullscreen, so also check that the window still covers its workspace.
  let is_leaving_fullscreen = !is_fullscreen
    && matches!(window.prev_state(), Some(WindowState::Fullscreen(_)))
    && window
      .workspace()
      .and_then(|workspace| workspace.max_workspace_rect().ok())
      .is_some_and(|workspace_rect| {
        window
          .native()
          .frame()
          .is_ok_and(|frame| frame.contains_rect(&workspace_rect.inset(1)))
      });

  // Only animate windows that are already shown, since windows being
  // shown are positioned right away. Maximized windows use the OS
  // animation.
  let is_animatable = (animations_config.window_move.enabled
    || animations_config.fullscreen.enabled)
    && is_positionable
    && matches!(window.display_state(), DisplayState::Shown)
    && (is_fullscreen
      || matches!(
        window.state(),
        WindowState::Tiling | WindowState::Floating(_)
      ));

  if !is_animatable {
    return None;
  }

  // Same coordinate space as `target`, which includes shadow borders.
  let current = window.native().frame_with_shadows().ok()?;

  if current == *target {
    return None;
  }

  let is_size_change = current.width() != target.width()
    || current.height() != target.height();

  // Entering or leaving fullscreen is animated by the `fullscreen` config
  // only, so that it happens instantly when that animation is off.
  if (is_fullscreen || is_leaving_fullscreen) && is_size_change {
    return animations_config.fullscreen.enabled.then(|| {
      MoveAnimationStart {
        from: current,
        animate_size: true,
        config: animations_config.fullscreen.clone(),
        delay: Duration::ZERO,
      }
    });
  }

  if !animations_config.window_move.enabled
    || current.x() == target.x() && current.y() == target.y()
  {
    return None;
  }

  Some(MoveAnimationStart {
    from: Rect::from_xy(
      current.x(),
      current.y(),
      target.width(),
      target.height(),
    ),
    animate_size: false,
    config: animations_config.window_move.clone(),
    delay: Duration::ZERO,
  })
}

/// Gets where a window of a newly displayed workspace starts sliding in
/// from (`workspace_switch`), or `None` if it doesn't slide in.
///
/// Every window slides into its own target frame, so the windows end up
/// exactly where the layout places them.
#[cfg(target_os = "windows")]
fn slide_in_start(
  window: &WindowContainer,
  target: &Rect,
  workspace_slide: &WorkspaceSlide,
  config: &UserConfig,
) -> Option<MoveAnimationStart> {
  let switch_config = &config.value.animations.workspace_switch;
  let hide_method = &config.value.general.hide_method;

  // With `HideMethod::PlaceInCorner`, a window only counts as shown once a
  // move event places it outside the corner, and the events of its own
  // animation are ignored.
  let is_slidable = switch_config.enabled
    && *hide_method != HideMethod::PlaceInCorner
    && matches!(
      window.state(),
      WindowState::Tiling | WindowState::Floating(_)
    );

  if !is_slidable {
    return None;
  }

  let workspace_rect = window.workspace()?.max_workspace_rect().ok()?;

  let stagger =
    Duration::from_millis(u64::from(switch_config.accordion_stagger_ms));

  let accordion_slide = accordion_slide(window, stagger);

  let side = accordion_slide
    .as_ref()
    .and_then(|accordion_slide| accordion_slide.side)
    .unwrap_or_else(|| workspace_slide.side());

  // A window waiting for its turn is kept cloaked, which only works with
  // `HideMethod::Cloak`. Otherwise it would sit visibly at its start
  // frame, so the accordion slides in all at once instead.
  let delay = accordion_slide
    .filter(|_| *hide_method == HideMethod::Cloak)
    .map_or(Duration::ZERO, |accordion_slide| accordion_slide.delay);

  Some(MoveAnimationStart {
    from: slide_start_frame(
      target,
      side,
      workspace_rect.width(),
      workspace_rect.height(),
    ),
    animate_size: false,
    config: switch_config.slide(),
    delay,
  })
}

/// Most stagger steps that an accordion's windows take to slide in. In a
/// larger accordion, the windows are spread over this many steps (closer
/// together), so that it doesn't take long to settle.
#[cfg(target_os = "windows")]
const MAX_ACCORDION_SLIDE_STEPS: u32 = 3;

/// How a window of an accordion slides in on a workspace switch.
#[cfg(target_os = "windows")]
struct AccordionSlide {
  /// Side to slide in from, or `None` for the focused window, which
  /// slides in from the side of the switch.
  side: Option<SlideSide>,

  /// How long to wait before sliding in.
  delay: Duration,
}

/// Gets how a window of an accordion slides in on a workspace switch, or
/// `None` if the window isn't in an accordion.
///
/// The windows slide in one at a time, `stagger` apart
/// (`accordion_stagger_ms`). The focused window goes first, so that it's
/// in place right away, then the others outward from it (see
/// `accordion_slide_order`), each from its own side of the focused
/// window: the windows before it come in from the left (or top) and the
/// ones after it from the right (or bottom).
#[cfg(target_os = "windows")]
fn accordion_slide(
  window: &WindowContainer,
  stagger: Duration,
) -> Option<AccordionSlide> {
  let accordion = window
    .direction_container()
    .filter(|parent| parent.tiling_layout() == TilingLayout::Accordion)?;

  let children = accordion.tiling_children().collect::<Vec<_>>();

  let position_of =
    |id: Uuid| children.iter().position(|child| child.id() == id);

  // Positions of the children, most recently focused first.
  let focus_order = accordion
    .child_focus_order()
    .filter_map(|child| position_of(child.id()))
    .collect::<Vec<_>>();

  let position = position_of(window.id())?;
  let focused_position = *focus_order.first()?;

  let is_horizontal =
    accordion.tiling_direction() == TilingDirection::Horizontal;

  let side = match position.cmp(&focused_position) {
    std::cmp::Ordering::Less if is_horizontal => Some(SlideSide::Left),
    std::cmp::Ordering::Less => Some(SlideSide::Top),
    std::cmp::Ordering::Greater if is_horizontal => Some(SlideSide::Right),
    std::cmp::Ordering::Greater => Some(SlideSide::Bottom),
    std::cmp::Ordering::Equal => None,
  };

  let slide_order = accordion_slide_order(&focus_order);
  let turn = slide_order.iter().position(|pos| *pos == position)?;

  Some(AccordionSlide {
    side,
    delay: accordion_slide_step(stagger, slide_order.len())
      * u32::try_from(turn).unwrap_or(u32::MAX),
  })
}

/// Gets the order that an accordion's children slide in, as their
/// positions, from their positions in focus order (most recently focused
/// first).
///
/// The focused child goes first, then the others by distance from it.
/// Children at the same distance (one on each side) go in focus order, so
/// that no two slide in together.
#[cfg(target_os = "windows")]
fn accordion_slide_order(focus_order: &[usize]) -> Vec<usize> {
  let Some(&focused_position) = focus_order.first() else {
    return Vec::new();
  };

  let mut order = focus_order.to_vec();

  // Stable, so children at the same distance keep their focus order.
  order.sort_by_key(|position| position.abs_diff(focused_position));
  order
}

/// Gets the time between an accordion's children starting to slide in.
///
/// That's `stagger`, unless the accordion has more children than fit in
/// `MAX_ACCORDION_SLIDE_STEPS` steps, in which case they're spread evenly
/// over those steps.
#[cfg(target_os = "windows")]
fn accordion_slide_step(
  stagger: Duration,
  child_count: usize,
) -> Duration {
  let steps =
    u32::try_from(child_count.saturating_sub(1)).unwrap_or(u32::MAX);

  if steps <= MAX_ACCORDION_SLIDE_STEPS {
    stagger
  } else {
    stagger * MAX_ACCORDION_SLIDE_STEPS / steps
  }
}

fn jump_cursor(
  focused_container: Container,
  state: &WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let cursor_jump = &config.value.general.cursor_jump;

  let jump_target = match cursor_jump.trigger {
    CursorJumpTrigger::WindowFocus => Some(focused_container),
    CursorJumpTrigger::MonitorFocus => {
      let target_monitor =
        focused_container.monitor().context("No monitor.")?;

      let cursor_monitor = state
        .dispatcher
        .cursor_position()
        .ok()
        .and_then(|pos| state.monitor_at_point(&pos));

      // Jump to the target monitor if the cursor is not already on it.
      cursor_monitor
        .filter(|monitor| monitor.id() != target_monitor.id())
        .map(|_| target_monitor.into())
    }
  };

  if let Some(jump_target) = jump_target {
    let center = jump_target.to_rect()?.center_point();

    if let Err(err) = state.dispatcher.set_cursor_position(&center) {
      tracing::warn!("Failed to set cursor position: {}", err);
    }
  }

  Ok(())
}

/// Window effects that a running animation sets, and that therefore
/// shouldn't be applied directly.
#[derive(Clone, Copy, Debug, Default)]
// LINT: The effects are only animated on Windows.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
struct AnimatedEffects {
  border: bool,
  transparency: bool,
}

/// Applies focus effects to the focused window, animating them if focus
/// has moved to it and a focus animation is configured.
fn apply_focused_window_effects(
  window: &WindowContainer,
  // LINT: `has_focus_changed` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  has_focus_changed: bool,
  state: &mut WmState,
  config: &UserConfig,
) {
  #[cfg(target_os = "windows")]
  if has_focus_changed {
    let animation_config = focus_animation_config(
      window,
      state.prev_effects_window.as_ref(),
      config,
    );

    if let Some((animation_config, animation)) =
      animation_config.and_then(|animation_config| {
        focus_animation_for(window, &animation_config, config)
          .map(|animation| (animation_config, animation))
      })
    {
      let animated_effects = AnimatedEffects {
        border: animation.animates_border,
        transparency: animation.animates_transparency,
      };

      apply_window_effects(
        window,
        true,
        animated_effects,
        &mut state.animations,
        config,
      );

      state.animations.start(
        window.native().id(),
        AnimationKind::Focus,
        Duration::from_millis(u64::from(animation_config.duration_ms)),
        animation_config.easing,
        animation.steps,
      );

      return;
    }
  }

  apply_window_effects(
    window,
    true,
    AnimatedEffects::default(),
    &mut state.animations,
    config,
  );
}

/// Gets the focus animation config for a window that just gained focus,
/// or `None` if no focus animation is enabled for it.
///
/// Focus switches within an accordion use the `accordion_focus` fade when
/// its style is `fade`. Its timing and start opacity replace those of
/// `window_focus`, whose `glow` effect still applies if enabled. Other
/// tiling windows were already visible, so they never fade.
#[cfg(target_os = "windows")]
fn focus_animation_config(
  window: &WindowContainer,
  prev_window: Option<&WindowContainer>,
  config: &UserConfig,
) -> Option<WindowFocusAnimationConfig> {
  let animations_config = &config.value.animations;
  let accordion_config = &animations_config.accordion_focus;
  let window_focus = &animations_config.window_focus;

  let is_accordion_fade = accordion_config.enabled
    && accordion_config.style == AccordionFocusStyle::Fade
    && accordion_switch(window, prev_window).is_some();

  if !is_accordion_fade {
    if !window_focus.enabled {
      return None;
    }

    // A tiling window outside an accordion switch was visible before it
    // gained focus, so fading it in would only make it flicker.
    let effects = window_focus
      .effects
      .iter()
      .filter(|effect| {
        **effect != FocusAnimationEffect::Fade
          || !matches!(window, WindowContainer::TilingWindow(_))
      })
      .copied()
      .collect::<Vec<_>>();

    return (!effects.is_empty()).then(|| WindowFocusAnimationConfig {
      effects,
      ..window_focus.clone()
    });
  }

  let mut effects = vec![FocusAnimationEffect::Fade];

  if window_focus.enabled
    && window_focus.effects.contains(&FocusAnimationEffect::Glow)
  {
    effects.push(FocusAnimationEffect::Glow);
  }

  Some(WindowFocusAnimationConfig {
    enabled: true,
    effects,
    duration_ms: accordion_config.duration_ms,
    easing: accordion_config.easing,
    fade_from: accordion_config.fade_from.clone(),
    glow_color: window_focus.glow_color.clone(),
  })
}

/// Builds the focus animation for a window that just gained focus, or
/// returns `None` if it shouldn't be animated.
///
/// Only windows that were already shown are animated.
#[cfg(target_os = "windows")]
fn focus_animation_for(
  window: &WindowContainer,
  animation_config: &WindowFocusAnimationConfig,
  config: &UserConfig,
) -> Option<FocusAnimation> {
  // Only fade windows that were already visible. A window that is being
  // shown (e.g. by a workspace switch, which hides the previous
  // workspace's windows instantly) would otherwise reveal the desktop
  // behind it while it fades in.
  if window.display_state() != DisplayState::Shown
    || matches!(window.state(), WindowState::Minimized)
  {
    return None;
  }

  focus_animation(
    &window.native(),
    animation_config,
    &config.value.window_effects,
  )
}

fn apply_window_effects(
  // LINT: `window` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  window: &WindowContainer,
  is_focused: bool,
  // LINT: `animated_effects` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  animated_effects: AnimatedEffects,
  // LINT: `animations` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  animations: &mut WindowAnimations,
  config: &UserConfig,
) {
  // Finish any focus animation first, so that it can't overwrite the
  // effects applied below.
  #[cfg(target_os = "windows")]
  animations.cancel(window.native().id(), AnimationKind::Focus);

  let window_effects = &config.value.window_effects;

  // LINT: `effect_config` is only used on Windows.
  #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
  let effect_config = if is_focused {
    &window_effects.focused_window
  } else {
    &window_effects.other_windows
  };

  // Skip if both focused + non-focused window effects are disabled.
  #[cfg(target_os = "windows")]
  if (window_effects.focused_window.border.enabled
    || window_effects.other_windows.border.enabled)
    && !animated_effects.border
  {
    apply_border_effect(window, effect_config);
  }

  #[cfg(target_os = "windows")]
  if window_effects.focused_window.hide_title_bar.enabled
    || window_effects.other_windows.hide_title_bar.enabled
  {
    apply_hide_title_bar_effect(window, effect_config);
  }

  #[cfg(target_os = "windows")]
  if window_effects.focused_window.corner_style.enabled
    || window_effects.other_windows.corner_style.enabled
  {
    apply_corner_effect(window, effect_config);
  }

  #[cfg(target_os = "windows")]
  if (window_effects.focused_window.transparency.enabled
    || window_effects.other_windows.transparency.enabled)
    && !animated_effects.transparency
  {
    apply_transparency_effect(window, effect_config);
  }
}

#[cfg(target_os = "windows")]
fn apply_border_effect(
  window: &WindowContainer,
  effect_config: &WindowEffectConfig,
) {
  let border_color = if effect_config.border.enabled {
    Some(&effect_config.border.color)
  } else {
    None
  };

  _ = window.native().set_border_color(border_color);

  let native = window.native().clone();
  let border_color = border_color.cloned();

  // Re-apply border color after a short delay to better handle
  // windows that change it themselves.
  tokio::task::spawn(async move {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    _ = native.set_border_color(border_color.as_ref());
  });
}

#[cfg(target_os = "windows")]
fn apply_hide_title_bar_effect(
  window: &WindowContainer,
  effect_config: &WindowEffectConfig,
) {
  _ = window
    .native()
    .set_title_bar_visibility(!effect_config.hide_title_bar.enabled);
}

#[cfg(target_os = "windows")]
fn apply_corner_effect(
  window: &WindowContainer,
  effect_config: &WindowEffectConfig,
) {
  let corner_style = if effect_config.corner_style.enabled {
    &effect_config.corner_style.style
  } else {
    &CornerStyle::Default
  };

  _ = window.native().set_corner_style(corner_style);
}

#[cfg(target_os = "windows")]
fn apply_transparency_effect(
  window: &WindowContainer,
  effect_config: &WindowEffectConfig,
) {
  let transparency = if effect_config.transparency.enabled {
    &effect_config.transparency.opacity
  } else {
    // Reset the transparency to default.
    &OpacityValue::from_alpha(u8::MAX)
  };

  _ = window.native().set_transparency(transparency);
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
  use std::time::Duration;

  use wm_platform::{WindowId, WindowZOrder};

  use super::{
    accordion_slide_order, accordion_slide_step, stacked_z_orders,
  };

  /// Bug report: focusing a window beside an accordion placed every
  /// accordion window right after the focused one, the least recently
  /// focused first, so the hidden one flashed on top of the shown one (and
  /// sometimes stayed there).
  #[test]
  fn windows_are_stacked_in_focus_order() {
    let z_orders = stacked_z_orders([
      (WindowId(1), false),
      (WindowId(2), false),
      (WindowId(3), false),
    ]);

    assert_eq!(
      z_orders,
      vec![
        WindowZOrder::Normal,
        WindowZOrder::AfterWindow(WindowId(1)),
        WindowZOrder::AfterWindow(WindowId(2)),
      ]
    );
  }

  #[test]
  fn windows_shown_on_top_are_never_placed_after() {
    let z_orders = stacked_z_orders([
      (WindowId(1), true),
      (WindowId(2), false),
      (WindowId(3), true),
      (WindowId(4), false),
    ]);

    assert_eq!(
      z_orders,
      vec![
        WindowZOrder::Normal,
        WindowZOrder::Normal,
        WindowZOrder::AfterWindow(WindowId(2)),
        WindowZOrder::AfterWindow(WindowId(2)),
      ]
    );
  }

  #[test]
  fn focused_accordion_window_slides_in_first() {
    assert_eq!(accordion_slide_order(&[0, 1, 2]), vec![0, 1, 2]);
    assert_eq!(accordion_slide_order(&[2, 0, 1]), vec![2, 1, 0]);
  }

  #[test]
  fn windows_at_same_distance_take_turns_in_focus_order() {
    // Focused in the middle: its neighbours go one after another, the
    // more recently focused one first.
    assert_eq!(accordion_slide_order(&[1, 2, 0]), vec![1, 2, 0]);
    assert_eq!(accordion_slide_order(&[1, 0, 2]), vec![1, 0, 2]);
    assert_eq!(
      accordion_slide_order(&[2, 4, 1, 0, 3]),
      vec![2, 1, 3, 4, 0]
    );
  }

  #[test]
  fn no_two_windows_share_a_turn() {
    let order = accordion_slide_order(&[3, 0, 6, 1, 5, 2, 4]);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..7).collect::<Vec<_>>());
    assert_eq!(order[0], 3);
  }

  #[test]
  fn large_accordions_are_spread_over_max_steps() {
    let stagger = Duration::from_millis(300);

    assert_eq!(accordion_slide_step(stagger, 1), stagger);
    assert_eq!(accordion_slide_step(stagger, 4), stagger);
    assert_eq!(
      accordion_slide_step(stagger, 7),
      Duration::from_millis(150)
    );
  }
}
