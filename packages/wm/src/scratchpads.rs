use std::{
  collections::{HashMap, HashSet},
  time::{Duration, Instant},
};

use uuid::Uuid;
use wm_common::{
  InvokeResizeScratchpadCommand, InvokeScratchpadStep, ScratchpadPosition,
};
use wm_platform::{Direction, LengthValue, NativeWindow, Rect, WindowId};

use crate::models::NonTilingWindow;

/// How long after a scratchpad's `launch` command runs that a new
/// matching window still becomes that scratchpad. Desktop apps built on
/// web runtimes can take several seconds to open their first window.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);

/// A window that belongs to a scratchpad.
#[derive(Clone, Debug)]
pub struct ScratchpadEntry {
  /// Name of the scratchpad, or `None` for windows sent to the
  /// scratchpad without a name.
  pub name: Option<String>,

  /// ID of the window's container. It is kept when the window changes
  /// between tiling and non-tiling.
  pub window_id: Uuid,

  /// The native window.
  pub native: NativeWindow,

  /// The window while it's hidden. Hidden scratchpad windows are
  /// detached from the container tree, so that focus, workspace and
  /// layout logic never sees them.
  pub stashed: Option<NonTilingWindow>,

  /// ID of the container that had focus right before the scratchpad was
  /// shown. Focus goes back to it when the scratchpad is hidden.
  pub prev_focus_id: Option<Uuid>,
}

impl ScratchpadEntry {
  /// Creates an entry for a window that is currently in the container
  /// tree.
  pub fn new(
    name: Option<String>,
    window_id: Uuid,
    native: NativeWindow,
  ) -> Self {
    Self {
      name,
      window_id,
      native,
      stashed: None,
      prev_focus_id: None,
    }
  }

  /// Whether the window is hidden.
  pub fn is_stashed(&self) -> bool {
    self.stashed.is_some()
  }

  /// Gets the key under which the entry's placement is remembered.
  ///
  /// Named scratchpads remember it by name, so that it's kept when their
  /// window is closed and launched again.
  pub fn placement_key(&self) -> PlacementKey {
    match &self.name {
      Some(name) => PlacementKey::Name(name.clone()),
      None => PlacementKey::Window(self.window_id),
    }
  }
}

/// Key under which a scratchpad's placement is remembered.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum PlacementKey {
  /// A named scratchpad from the config.
  Name(String),

  /// An unnamed scratchpad window.
  Window(Uuid),
}

/// A placement relative to a workspace, as fractions of its size, so that
/// it fits workspaces of other sizes (e.g. on another monitor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelativePlacement {
  x: f32,
  y: f32,
  width: f32,
  height: f32,
}

impl RelativePlacement {
  /// Gets the placement of `rect` relative to `area`.
  ///
  /// Returns `None` if `area` is empty.
  #[must_use]
  #[allow(clippy::cast_precision_loss)]
  pub fn from_rect(rect: &Rect, area: &Rect) -> Option<Self> {
    if area.width() <= 0 || area.height() <= 0 {
      return None;
    }

    let area_width = area.width() as f32;
    let area_height = area.height() as f32;

    Some(Self {
      x: (rect.left - area.left) as f32 / area_width,
      y: (rect.top - area.top) as f32 / area_height,
      width: rect.width() as f32 / area_width,
      height: rect.height() as f32 / area_height,
    })
  }

  /// Gets the placement within `area`. The result is kept inside `area`,
  /// so a placement that was partly off-screen is pulled back in.
  #[must_use]
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  pub fn to_rect(self, area: &Rect) -> Rect {
    let area_width = area.width().max(1);
    let area_height = area.height().max(1);

    let width = ((self.width * area_width as f32).round() as i32)
      .clamp(1, area_width);
    let height = ((self.height * area_height as f32).round() as i32)
      .clamp(1, area_height);

    let x = ((self.x * area_width as f32).round() as i32)
      .clamp(0, area_width - width);
    let y = ((self.y * area_height as f32).round() as i32)
      .clamp(0, area_height - height);

    Rect::from_xy(area.left + x, area.top + y, width, height)
  }
}

/// A size the user gave a scratchpad at a position with
/// `resize-scratchpad`, as fractions of the area it's placed in (the
/// workspace minus its margins), so that it fits workspaces of other
/// sizes and DPIs.
///
/// An axis that wasn't resized is `None`, and keeps the configured or
/// default size of the position, e.g. the height of a sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResizedSize {
  width: Option<f32>,
  height: Option<f32>,
}

impl ResizedSize {
  /// Gets the size of `rect` relative to `inner` (the workspace minus
  /// margins), along the axes that a resize at `anchor` changes.
  ///
  /// Returns `None` if `inner` is empty.
  #[must_use]
  #[allow(clippy::cast_precision_loss)]
  pub fn from_rect(
    rect: &Rect,
    inner: &Rect,
    anchor: ResizeAnchor,
  ) -> Option<Self> {
    if inner.width() <= 0 || inner.height() <= 0 {
      return None;
    }

    let (resizes_width, resizes_height) = anchor.axes();

    Some(Self {
      width: resizes_width
        .then(|| rect.width() as f32 / inner.width() as f32),
      height: resizes_height
        .then(|| rect.height() as f32 / inner.height() as f32),
    })
  }

  /// Combines this size with a newer one: the newer one's axes win, and
  /// axes it didn't resize keep this size.
  #[must_use]
  pub fn merged(self, newer: Self) -> Self {
    Self {
      width: newer.width.or(self.width),
      height: newer.height.or(self.height),
    }
  }

  /// Gets the width in pixels within an area of the given width, if the
  /// width was resized.
  #[must_use]
  pub fn width_px(&self, inner_width: i32) -> Option<i32> {
    self.width.map(|width| fraction_to_px(width, inner_width))
  }

  /// Gets the height in pixels within an area of the given height, if
  /// the height was resized.
  #[must_use]
  pub fn height_px(&self, inner_height: i32) -> Option<i32> {
    self
      .height
      .map(|height| fraction_to_px(height, inner_height))
  }
}

/// Gets a fraction of a length in pixels, rounded to the nearest pixel.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn fraction_to_px(fraction: f32, total: i32) -> i32 {
  (fraction * total as f32).round() as i32
}

/// Where a scratchpad is when it's resized with `resize-scratchpad`,
/// which decides which axes change and what it stays against.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResizeAnchor {
  /// At a position: docked to an edge, or at its configured position
  /// (an edge or the center) while the user hasn't moved it.
  At(ScratchpadPosition),

  /// Placed freely by the user (dragged, undocked, or a stash window).
  Free,
}

impl ResizeAnchor {
  /// Gets which axes a resize changes, as `(width, height)`.
  ///
  /// At the left or right edge only the width changes, at the top or
  /// bottom edge only the height, and otherwise both.
  #[must_use]
  pub fn axes(self) -> (bool, bool) {
    match self {
      Self::At(ScratchpadPosition::Left | ScratchpadPosition::Right) => {
        (true, false)
      }
      Self::At(ScratchpadPosition::Top | ScratchpadPosition::Bottom) => {
        (false, true)
      }
      Self::At(ScratchpadPosition::Center) | Self::Free => (true, true),
    }
  }
}

/// Gets where a scratchpad is for `resize-scratchpad`.
///
/// `dock` is the edge it's docked to, if any. `configured_position` is
/// the position it's configured at, while it's still at its configured
/// placement (i.e. not moved by the user).
#[must_use]
pub fn resize_anchor(
  dock: Option<Dock>,
  configured_position: Option<ScratchpadPosition>,
) -> ResizeAnchor {
  dock
    .map(|dock| dock.edge)
    .or(configured_position)
    .map_or(ResizeAnchor::Free, ResizeAnchor::At)
}

/// Whether `resize-scratchpad` grows or shrinks the scratchpad.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SizeChange {
  /// Makes it larger.
  Grow,

  /// Makes it smaller.
  Shrink,
}

impl From<&InvokeResizeScratchpadCommand> for SizeChange {
  fn from(command: &InvokeResizeScratchpadCommand) -> Self {
    if command.shrink {
      Self::Shrink
    } else {
      Self::Grow
    }
  }
}

/// Smallest size of a scratchpad resized with `resize-scratchpad`, as a
/// fraction of the workspace's size along each axis.
pub const MIN_RESIZED_FRACTION: f32 = 0.1;

/// Smallest size of a scratchpad resized with `resize-scratchpad`, in
/// pixels at a scale factor of 1. Scaled like other pixel lengths.
pub const MIN_RESIZED_PX: f32 = 100.0;

/// Differences between where a window was placed and where it is that
/// are this small (in pixels) come from rounding, not from the app.
const FRAME_TOLERANCE_PX: i32 = 1;

/// Where a scratchpad window was placed, and where it really is.
///
/// They differ when the app didn't follow the last placement, e.g. a
/// terminal with a minimum width that's shrunk below it: Windows then
/// keeps its left edge and enforces the minimum, so a sidebar on the
/// right sticks out past the edge.
#[derive(Clone, Debug, PartialEq)]
pub struct ScratchpadFrame {
  /// The placement the WM gave the window.
  pub placed: Rect,

  /// Where the window really is, in the same coordinates as `placed`.
  pub actual: Rect,
}

impl ScratchpadFrame {
  /// Gets the frame of a window that is where it was placed.
  #[must_use]
  pub fn at(placed: Rect) -> Self {
    Self {
      actual: placed.clone(),
      placed,
    }
  }

  /// Gets the frame of a window placed at `placed`, whose native frame
  /// should then be `expected_native` (`placed` plus its borders and
  /// shadows) but is `actual_native`.
  #[must_use]
  pub fn new(
    placed: Rect,
    expected_native: &Rect,
    actual_native: &Rect,
  ) -> Self {
    let actual = Rect::from_ltrb(
      placed.left + actual_native.left - expected_native.left,
      placed.top + actual_native.top - expected_native.top,
      placed.right + actual_native.right - expected_native.right,
      placed.bottom + actual_native.bottom - expected_native.bottom,
    );

    Self { placed, actual }
  }
}

/// Gets where a scratchpad goes when it's grown or shrunk by `step`
/// with `resize-scratchpad`.
///
/// `area` is the workspace (inside its outer gaps), and `margin` the
/// scratchpad's margin. Along each axis that changes (see
/// `ResizeAnchor::axes`), the size changes by `step` (a percentage of
/// the workspace's size along that axis, or pixels, at least 1 pixel)
/// and is clamped:
///
/// - never larger than the workspace minus the margins;
/// - never smaller than `MIN_RESIZED_FRACTION` of the workspace, nor than
///   `MIN_RESIZED_PX` (scaled). Shrinking never makes a scratchpad that's
///   already smaller than that larger, though.
///
/// The size changes from the window's real size (`frame.actual`). If the
/// app refused the last change in the same direction (e.g. it's still
/// wider than it was placed when shrinking, because of its minimum
/// width), the size along that axis stays its real size instead of
/// moving further away from it.
///
/// At a position, the result is placed there like `scratchpad_rect`
/// (flush against its edge, inside the margins). A free one keeps its
/// real center, moved only as far as needed to stay inside the margins.
#[must_use]
pub fn resized_scratchpad_rect(
  frame: &ScratchpadFrame,
  anchor: ResizeAnchor,
  change: SizeChange,
  step: &LengthValue,
  margin: &LengthValue,
  area: &Rect,
  scale_factor: Option<f32>,
) -> Rect {
  let inner = inner_area(margin, area, scale_factor);
  let (resizes_width, resizes_height) = anchor.axes();

  let resize_axis = |placed: i32, actual: i32, total: i32, max: i32| {
    let step = step.to_px(total, scale_factor).max(1);
    let min = min_resized_length(total, scale_factor);

    if (actual - placed).abs() <= FRAME_TOLERANCE_PX {
      return resized_length(placed, change, step, min, max);
    }

    let is_refused = match change {
      SizeChange::Grow => actual < placed,
      SizeChange::Shrink => actual > placed,
    };

    if is_refused {
      actual.clamp(1, max.max(1))
    } else {
      resized_length(actual, change, step, min, max)
    }
  };

  let (placed, actual) = (&frame.placed, &frame.actual);

  let width = if resizes_width {
    resize_axis(
      placed.width(),
      actual.width(),
      area.width(),
      inner.width(),
    )
  } else {
    placed.width().clamp(1, inner.width())
  };

  let height = if resizes_height {
    resize_axis(
      placed.height(),
      actual.height(),
      area.height(),
      inner.height(),
    )
  } else {
    placed.height().clamp(1, inner.height())
  };

  match anchor {
    ResizeAnchor::At(position) => {
      position_in(position, width, height, &inner)
    }
    ResizeAnchor::Free => {
      let center = actual.center_point();
      let max_left = (inner.right - width).max(inner.left);
      let max_top = (inner.bottom - height).max(inner.top);

      Rect::from_xy(
        (center.x - width / 2).clamp(inner.left, max_left),
        (center.y - height / 2).clamp(inner.top, max_top),
        width,
        height,
      )
    }
  }
}

/// Gets a length grown or shrunk by `step`, clamped to `min..=max`
/// (see `resized_scratchpad_rect`).
fn resized_length(
  current: i32,
  change: SizeChange,
  step: i32,
  min: i32,
  max: i32,
) -> i32 {
  let max = max.max(1);
  let min = min.clamp(1, max);

  match change {
    SizeChange::Grow => current.saturating_add(step).clamp(min, max),
    SizeChange::Shrink => current
      .saturating_sub(step)
      .clamp(min.min(current).max(1), max),
  }
}

/// Gets the smallest length a scratchpad is resized to along an axis of
/// the workspace with the given length.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn min_resized_length(total: i32, scale_factor: Option<f32>) -> i32 {
  let fraction = fraction_to_px(MIN_RESIZED_FRACTION, total);
  let px = (MIN_RESIZED_PX * scale_factor.unwrap_or(1.0)).round() as i32;
  fraction.max(px)
}

/// A scratchpad docked to an edge of the workspace with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
  /// The edge it's docked to, or `Center` once it's taken off an edge.
  pub edge: ScratchpadPosition,
}

/// A scratchpad whose `launch` command was run and whose window hasn't
/// appeared yet.
#[derive(Clone, Debug)]
struct PendingLaunch {
  name: String,
  started_at: Instant,
}

impl PendingLaunch {
  /// Whether the launch is too old for a new window to still become its
  /// scratchpad.
  fn is_expired(&self, now: Instant) -> bool {
    now.saturating_duration_since(self.started_at) >= LAUNCH_TIMEOUT
  }
}

/// Which way to step through the stash's windows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StashStep {
  /// Towards the window after the current one.
  Next,

  /// Towards the window before the current one.
  Prev,
}

impl From<&InvokeScratchpadStep> for StashStep {
  fn from(step: &InvokeScratchpadStep) -> Self {
    if step.prev {
      Self::Prev
    } else {
      Self::Next
    }
  }
}

/// Windows that belong to scratchpads.
///
/// Unnamed scratchpad windows (sent with `send-to-scratchpad`) form the
/// stash. They're kept in the order they were sent, unless the user
/// reorders them, and one of them is the stash's current window: the one
/// `toggle-scratchpad` shows and hides.
#[derive(Debug, Default)]
pub struct Scratchpads {
  entries: Vec<ScratchpadEntry>,
  pending_launches: Vec<PendingLaunch>,

  /// The stash's current window (see `stash_current`).
  current: Option<Uuid>,

  /// Placements that the user gave scratchpads (by dragging or with
  /// commands), used instead of the configured placement when shown.
  placements: HashMap<PlacementKey, RelativePlacement>,

  /// Scratchpads that the user docked to an edge with the keyboard.
  docks: HashMap<PlacementKey, Dock>,

  /// Sizes that the user gave scratchpads at a position with
  /// `resize-scratchpad`, used instead of the configured or default size
  /// whenever they're at that position (docked to that edge, or at their
  /// configured position).
  sizes: HashMap<(PlacementKey, ScratchpadPosition), ResizedSize>,

  /// The window `resize-scratchpad` resized last, and its real size
  /// (width and height) when it did (see `swap_resize_size`).
  last_resize: Option<(Uuid, (i32, i32))>,

  /// Windows that stopped being scratchpads because the user placed them
  /// (see `release_scratchpad`). They aren't adopted by named scratchpads
  /// again, so that the user's window stays where they put it.
  released: HashSet<Uuid>,
}

impl Scratchpads {
  /// Records the real size of a window that `resize-scratchpad` is about
  /// to resize.
  ///
  /// Returns the real size it had when it was resized before, if it was
  /// also the last window resized, so that the caller can tell whether
  /// the app followed that resize.
  pub fn swap_resize_size(
    &mut self,
    window_id: Uuid,
    size: Option<(i32, i32)>,
  ) -> Option<(i32, i32)> {
    let previous = self
      .last_resize
      .filter(|(id, _)| *id == window_id)
      .map(|(_, size)| size);

    self.last_resize = size.map(|size| (window_id, size));
    previous
  }

  /// Gets all scratchpad entries.
  pub fn entries(&self) -> &[ScratchpadEntry] {
    &self.entries
  }

  /// Gets the entry of the scratchpad with the given name.
  pub fn by_name(&self, name: &str) -> Option<&ScratchpadEntry> {
    self
      .entries
      .iter()
      .find(|entry| entry.name.as_deref() == Some(name))
  }

  /// Gets the entry of the given window.
  pub fn by_window_id(&self, window_id: Uuid) -> Option<&ScratchpadEntry> {
    self
      .entries
      .iter()
      .find(|entry| entry.window_id == window_id)
  }

  /// Gets the entry of a hidden scratchpad window.
  pub fn stashed_by_native(
    &self,
    native: &NativeWindow,
  ) -> Option<&ScratchpadEntry> {
    self
      .entries
      .iter()
      .find(|entry| entry.is_stashed() && entry.native == *native)
  }

  /// Gets the entry of a hidden scratchpad window by its native ID.
  pub fn stashed_by_native_id(
    &self,
    native_id: WindowId,
  ) -> Option<&ScratchpadEntry> {
    self
      .entries
      .iter()
      .find(|entry| entry.is_stashed() && entry.native.id() == native_id)
  }

  /// Adds an entry. A window that already has an entry gets the new one
  /// in its place, so a stash window keeps its place in the stash's
  /// order. Other windows, and named scratchpad windows sent to the
  /// stash, are added at the end. A released window becomes a scratchpad
  /// again.
  ///
  /// Returns the entry of another window that previously had the same
  /// name, which no longer belongs to the scratchpad.
  pub fn insert(
    &mut self,
    entry: ScratchpadEntry,
  ) -> Option<ScratchpadEntry> {
    let window_id = entry.window_id;
    self.released.remove(&window_id);

    let displaced = entry
      .name
      .as_deref()
      .and_then(|name| {
        self.entries.iter().find(|other| {
          other.window_id != window_id
            && other.name.as_deref() == Some(name)
        })
      })
      .map(|displaced| displaced.window_id)
      .and_then(|displaced_id| self.remove(displaced_id));

    if let Some(name) = &entry.name {
      self.pending_launches.retain(|launch| launch.name != *name);
    }

    let index = self
      .entries
      .iter()
      .position(|other| other.window_id == window_id);

    // A named scratchpad window sent to the stash joins it at the end,
    // like any other window sent there.
    let joins_stash = index.is_some_and(|index| {
      self.entries[index].name.is_some() && entry.name.is_none()
    });

    if joins_stash {
      self.remove(window_id);
      self.entries.push(entry);
      return displaced;
    }

    match index {
      Some(index) => {
        self.forget_window_placement(window_id);

        let is_named = entry.name.is_some();
        self.entries[index] = entry;

        // A window that gets a name leaves the stash.
        if is_named && self.current == Some(window_id) {
          self.current = self.stashed_near(index);
        }
      }
      None => self.entries.push(entry),
    }

    displaced
  }

  /// Removes the entry of the given window, along with the placement
  /// remembered for it if it's unnamed.
  pub fn remove(&mut self, window_id: Uuid) -> Option<ScratchpadEntry> {
    let entry = self.take_entry(window_id)?;
    self.forget_window_placement(window_id);
    Some(entry)
  }

  /// Gets the stash's current window: the one `toggle-scratchpad` shows
  /// and hides. It's the window sent to the stash last, or the one the
  /// user cycled to or toggled last, and else the first in the stash.
  pub fn stash_current(&self) -> Option<Uuid> {
    self
      .current
      .filter(|window_id| self.stash_ids().any(|id| id == *window_id))
      .or_else(|| self.stash_ids().next())
  }

  /// Makes the given window the stash's current window, if it's in the
  /// stash.
  pub fn set_stash_current(&mut self, window_id: Uuid) {
    if self.stash_ids().any(|id| id == window_id) {
      self.current = Some(window_id);
    }
  }

  /// Gets the window of the stash after or before its current window,
  /// wrapping around at either end.
  ///
  /// Returns `None` if the stash is empty, and the current window if
  /// it's the only one.
  pub fn stash_neighbor(&self, step: StashStep) -> Option<Uuid> {
    let current = self.stash_current()?;
    let stash = self.stash_ids().collect::<Vec<_>>();
    let index = stash.iter().position(|id| *id == current)?;

    let neighbor = match step {
      StashStep::Next => (index + 1) % stash.len(),
      StashStep::Prev => (index + stash.len() - 1) % stash.len(),
    };

    stash.get(neighbor).copied()
  }

  /// Moves the stash's current window one place in its order, past the
  /// stash window after or before it. Named scratchpads don't count.
  ///
  /// Returns `false` if it's already at that end of the stash (or the
  /// stash is empty).
  pub fn reorder_stash_current(&mut self, step: StashStep) -> bool {
    let Some(current) = self.stash_current() else {
      return false;
    };

    let Some(index) = self
      .entries
      .iter()
      .position(|entry| entry.window_id == current)
    else {
      return false;
    };

    let neighbor = match step {
      StashStep::Next => self.entries[index + 1..]
        .iter()
        .position(|entry| entry.name.is_none())
        .map(|offset| index + 1 + offset),
      StashStep::Prev => self.entries[..index]
        .iter()
        .rposition(|entry| entry.name.is_none()),
    };

    let Some(neighbor) = neighbor else {
      return false;
    };

    self.entries.swap(index, neighbor);
    self.current = Some(current);
    true
  }

  /// Gets the windows of the stash (the unnamed scratchpad windows), in
  /// order.
  fn stash_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
    self
      .entries
      .iter()
      .filter(|entry| entry.name.is_none())
      .map(|entry| entry.window_id)
  }

  /// Gets the stash window at or after the given index, or else the last
  /// one before it, e.g. to become current when the current one leaves.
  fn stashed_near(&self, index: usize) -> Option<Uuid> {
    let is_stashed = |entry: &&ScratchpadEntry| entry.name.is_none();

    self
      .entries
      .iter()
      .skip(index)
      .find(is_stashed)
      .or_else(|| self.entries.iter().take(index).rev().find(is_stashed))
      .map(|entry| entry.window_id)
  }

  /// Forgets the placement, dock and sizes of an unnamed scratchpad
  /// window.
  fn forget_window_placement(&mut self, window_id: Uuid) {
    self.forget_placement(&PlacementKey::Window(window_id));
  }

  /// Takes the entry of the given window out of the list, keeping the
  /// placements remembered for it. If it was the stash's current window,
  /// the stash window that took its place (or else the one before it)
  /// becomes current.
  fn take_entry(&mut self, window_id: Uuid) -> Option<ScratchpadEntry> {
    let index = self
      .entries
      .iter()
      .position(|entry| entry.window_id == window_id)?;

    let entry = self.entries.remove(index);

    if self.current == Some(window_id) {
      self.current = self.stashed_near(index);
    }

    Some(entry)
  }

  /// Records that the window stopped being a scratchpad because the user
  /// placed it.
  pub fn mark_released(&mut self, window_id: Uuid) {
    self.released.insert(window_id);
  }

  /// Whether the window stopped being a scratchpad because the user
  /// placed it, and so isn't adopted by a named scratchpad again.
  pub fn is_released(&self, window_id: Uuid) -> bool {
    self.released.contains(&window_id)
  }

  /// Forgets released windows for which `is_valid` returns `false`, e.g.
  /// windows that are no longer managed.
  pub fn retain_released(&mut self, is_valid: impl Fn(Uuid) -> bool) {
    self.released.retain(|window_id| is_valid(*window_id));
  }

  /// Sets the container to focus when the given scratchpad is hidden.
  pub fn set_prev_focus(
    &mut self,
    window_id: Uuid,
    focus_id: Option<Uuid>,
  ) {
    if let Some(entry) = self
      .entries
      .iter_mut()
      .find(|entry| entry.window_id == window_id)
    {
      entry.prev_focus_id = focus_id;
    }
  }

  /// Gets the placement remembered for the given key.
  pub fn placement(
    &self,
    key: &PlacementKey,
  ) -> Option<RelativePlacement> {
    self.placements.get(key).copied()
  }

  /// Remembers the placement for the given key.
  pub fn remember_placement(
    &mut self,
    key: PlacementKey,
    placement: RelativePlacement,
  ) {
    self.placements.insert(key, placement);
  }

  /// Gets the edge the given scratchpad is docked to, if any.
  pub fn dock(&self, key: &PlacementKey) -> Option<Dock> {
    self.docks.get(key).copied()
  }

  /// Records that the given scratchpad is docked to an edge.
  pub fn set_dock(&mut self, key: PlacementKey, dock: Dock) {
    self.docks.insert(key, dock);
  }

  /// Records that the given scratchpad is no longer docked to an edge.
  ///
  /// Returns the dock it had, if any.
  pub fn undock(&mut self, key: &PlacementKey) -> Option<Dock> {
    self.docks.remove(key)
  }

  /// Gets the size the given scratchpad was resized to at a position, if
  /// any.
  pub fn resized_size(
    &self,
    key: &PlacementKey,
    position: ScratchpadPosition,
  ) -> Option<ResizedSize> {
    self.sizes.get(&(key.clone(), position)).copied()
  }

  /// Remembers the size the given scratchpad was resized to at a
  /// position. Axes that `size` doesn't cover keep the size remembered
  /// for them, if any.
  pub fn remember_size(
    &mut self,
    key: PlacementKey,
    position: ScratchpadPosition,
    size: ResizedSize,
  ) {
    let size = self
      .resized_size(&key, position)
      .map_or(size, |previous| previous.merged(size));

    self.sizes.insert((key, position), size);
  }

  /// Forgets the placement remembered for the given key, its dock and
  /// the sizes it was resized to.
  ///
  /// Returns whether a placement was remembered.
  pub fn forget_placement(&mut self, key: &PlacementKey) -> bool {
    self.docks.remove(key);
    self.sizes.retain(|(sized_key, _), _| sized_key != key);
    self.placements.remove(key).is_some()
  }

  /// Forgets all remembered placements, docks and sizes, e.g. when the
  /// config is reloaded.
  pub fn forget_all_placements(&mut self) {
    self.placements.clear();
    self.docks.clear();
    self.sizes.clear();
  }

  /// Takes the hidden window of the given entry, which marks it as shown.
  pub fn take_stashed(
    &mut self,
    window_id: Uuid,
  ) -> Option<NonTilingWindow> {
    self
      .entries
      .iter_mut()
      .find(|entry| entry.window_id == window_id)
      .and_then(|entry| entry.stashed.take())
  }

  /// Stores the hidden window of the given entry. It keeps its place in
  /// the stash's order, so that hiding a window doesn't reorder it.
  pub fn stash(&mut self, window_id: Uuid, window: NonTilingWindow) {
    if let Some(entry) = self
      .entries
      .iter_mut()
      .find(|entry| entry.window_id == window_id)
    {
      entry.stashed = Some(window);
    }
  }

  /// Removes hidden windows that no longer exist.
  ///
  /// Returns the removed entries.
  pub fn remove_invalid_stashed(&mut self) -> Vec<ScratchpadEntry> {
    let invalid_ids = self
      .entries
      .iter()
      .filter(|entry| entry.is_stashed() && !entry.native.is_valid())
      .map(|entry| entry.window_id)
      .collect::<Vec<_>>();

    // Removed one by one, so that the stash's current window moves on to
    // the next one as usual.
    invalid_ids
      .into_iter()
      .filter_map(|window_id| self.remove(window_id))
      .collect()
  }

  /// Takes all hidden windows, e.g. to restore them on exit.
  pub fn take_all_stashed(&mut self) -> Vec<NonTilingWindow> {
    self
      .entries
      .iter_mut()
      .filter_map(|entry| entry.stashed.take())
      .collect()
  }

  /// Records that the `launch` command of the named scratchpad was run.
  pub fn start_launch(&mut self, name: &str, now: Instant) {
    self.pending_launches.retain(|launch| launch.name != name);
    self.pending_launches.push(PendingLaunch {
      name: name.to_string(),
      started_at: now,
    });
  }

  /// Gets the names of scratchpads launched within the last
  /// `LAUNCH_TIMEOUT`, oldest first.
  pub fn pending_launches(&self, now: Instant) -> Vec<String> {
    self
      .pending_launches
      .iter()
      .filter(|launch| !launch.is_expired(now))
      .map(|launch| launch.name.clone())
      .collect()
  }

  /// Forgets launches older than `LAUNCH_TIMEOUT`, whose window never
  /// appeared.
  ///
  /// Returns the names of their scratchpads.
  pub fn expire_launches(&mut self, now: Instant) -> Vec<String> {
    let (expired, pending) = std::mem::take(&mut self.pending_launches)
      .into_iter()
      .partition::<Vec<_>, _>(|launch| launch.is_expired(now));

    self.pending_launches = pending;
    expired.into_iter().map(|launch| launch.name).collect()
  }
}

/// Gets the position a scratchpad is docked to when moved in a direction
/// with the keyboard. `Center` stands for a scratchpad that isn't docked
/// to an edge, wherever it is.
///
/// The positions form a cross: from the center, a direction docks to
/// that edge. From an edge, the opposite direction goes back to the
/// center, and any other direction docks to that edge.
#[must_use]
pub fn dock_position(
  current: ScratchpadPosition,
  direction: &Direction,
) -> ScratchpadPosition {
  match (current, direction) {
    (ScratchpadPosition::Left, Direction::Right)
    | (ScratchpadPosition::Right, Direction::Left)
    | (ScratchpadPosition::Top, Direction::Down)
    | (ScratchpadPosition::Bottom, Direction::Up) => {
      ScratchpadPosition::Center
    }
    (_, Direction::Left) => ScratchpadPosition::Left,
    (_, Direction::Right) => ScratchpadPosition::Right,
    (_, Direction::Up) => ScratchpadPosition::Top,
    (_, Direction::Down) => ScratchpadPosition::Bottom,
  }
}

/// What moving a scratchpad in a direction with the keyboard does (see
/// `dock_action`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DockAction {
  /// Dock it to the given edge.
  DockTo(ScratchpadPosition),

  /// Take it off its edge, to the center (at its size there).
  Center,
}

/// Gets what moving a scratchpad in a direction does.
///
/// `dock` is the edge it's docked to, if any. `configured_edge` is the
/// edge it's configured at, while it's still at its configured placement
/// (i.e. not moved by the user); it then counts as docked there, so the
/// opposite direction centers it.
#[must_use]
pub fn dock_action(
  dock: Option<Dock>,
  configured_edge: Option<ScratchpadPosition>,
  direction: &Direction,
) -> DockAction {
  let current = dock
    .map(|dock| dock.edge)
    .or(configured_edge)
    .unwrap_or(ScratchpadPosition::Center);

  match dock_position(current, direction) {
    ScratchpadPosition::Center => DockAction::Center,
    edge => DockAction::DockTo(edge),
  }
}

/// Gets where a scratchpad is shown within the given area (the
/// workspace, inside its outer gaps).
///
/// The size is `resized` along the axes the user resized (see
/// `ResizedSize`), and else `width` and `height`. It's clamped to the
/// area minus the margins, and the scratchpad is centered along the edge
/// that it's docked to.
#[must_use]
pub fn scratchpad_rect(
  position: ScratchpadPosition,
  width: &LengthValue,
  height: &LengthValue,
  margin: &LengthValue,
  area: &Rect,
  scale_factor: Option<f32>,
  resized: Option<ResizedSize>,
) -> Rect {
  let inner = inner_area(margin, area, scale_factor);
  let resized = resized.unwrap_or_default();

  let width = resized
    .width_px(inner.width())
    .unwrap_or_else(|| width.to_px(inner.width(), scale_factor))
    .clamp(1, inner.width());
  let height = resized
    .height_px(inner.height())
    .unwrap_or_else(|| height.to_px(inner.height(), scale_factor))
    .clamp(1, inner.height());

  position_in(position, width, height, &inner)
}

/// Gets the area a scratchpad is placed in: the given area (the
/// workspace, inside its outer gaps) minus the margin on each side. It's
/// at least 1 pixel wide and high.
#[must_use]
pub fn inner_area(
  margin: &LengthValue,
  area: &Rect,
  scale_factor: Option<f32>,
) -> Rect {
  let margin_x = margin.to_px(area.width(), scale_factor).max(0);
  let margin_y = margin.to_px(area.height(), scale_factor).max(0);

  Rect::from_ltrb(
    area.left + margin_x,
    area.top + margin_y,
    (area.right - margin_x).max(area.left + margin_x + 1),
    (area.bottom - margin_y).max(area.top + margin_y + 1),
  )
}

/// Gets the rect of the given size at a position within `inner`: flush
/// against its edge and centered along it, or centered.
fn position_in(
  position: ScratchpadPosition,
  width: i32,
  height: i32,
  inner: &Rect,
) -> Rect {
  let centered_x = inner.left + (inner.width() - width) / 2;
  let centered_y = inner.top + (inner.height() - height) / 2;

  let (x, y) = match position {
    ScratchpadPosition::Center => (centered_x, centered_y),
    ScratchpadPosition::Top => (centered_x, inner.top),
    ScratchpadPosition::Bottom => (centered_x, inner.bottom - height),
    ScratchpadPosition::Left => (inner.left, centered_y),
    ScratchpadPosition::Right => (inner.right - width, centered_y),
  };

  Rect::from_xy(x, y, width, height)
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use uuid::Uuid;
  use wm_common::ScratchpadPosition;
  use wm_platform::{Direction, LengthValue, NativeWindow, Rect};

  use super::{
    dock_action, dock_position, inner_area, resize_anchor,
    resized_scratchpad_rect, scratchpad_rect, Dock, DockAction,
    PlacementKey, RelativePlacement, ResizeAnchor, ResizedSize,
    ScratchpadEntry, ScratchpadFrame, Scratchpads, SizeChange, StashStep,
    LAUNCH_TIMEOUT,
  };
  use crate::models::NonTilingWindow;

  /// Parses a length such as `50%` or `20px`.
  fn length(value: &str) -> LengthValue {
    value.parse().expect("valid length")
  }

  /// Creates an entry for a new window.
  fn entry(name: Option<&str>) -> ScratchpadEntry {
    ScratchpadEntry::new(
      name.map(ToString::to_string),
      Uuid::new_v4(),
      NativeWindow::mock(),
    )
  }

  /// Gets the rect for the given position with its default size.
  fn default_rect(position: ScratchpadPosition) -> Rect {
    let (width, height) = position.default_size();
    let area = Rect::from_xy(0, 0, 1000, 800);
    scratchpad_rect(
      position,
      &width,
      &height,
      &length("0px"),
      &area,
      None,
      None,
    )
  }

  #[test]
  fn places_each_position_with_its_default_size() {
    assert_eq!(
      default_rect(ScratchpadPosition::Center),
      Rect::from_xy(150, 120, 700, 560)
    );
    assert_eq!(
      default_rect(ScratchpadPosition::Top),
      Rect::from_xy(0, 0, 1000, 320)
    );
    assert_eq!(
      default_rect(ScratchpadPosition::Bottom),
      Rect::from_xy(0, 480, 1000, 320)
    );
    assert_eq!(
      default_rect(ScratchpadPosition::Left),
      Rect::from_xy(0, 0, 300, 800)
    );
    assert_eq!(
      default_rect(ScratchpadPosition::Right),
      Rect::from_xy(700, 0, 300, 800)
    );
  }

  #[test]
  fn applies_margin_and_offset_area() {
    let area = Rect::from_xy(100, 50, 1000, 800);
    let rect = scratchpad_rect(
      ScratchpadPosition::Bottom,
      &length("50%"),
      &length("200px"),
      &length("10px"),
      &area,
      None,
      None,
    );

    // Inner area is 980x780 at (110, 60); the bar is centered along it.
    assert_eq!(rect, Rect::from_xy(355, 640, 490, 200));
  }

  #[test]
  fn scales_pixel_lengths() {
    let area = Rect::from_xy(0, 0, 1000, 800);
    let rect = scratchpad_rect(
      ScratchpadPosition::Left,
      &length("200px"),
      &length("100%"),
      &length("0px"),
      &area,
      Some(1.5),
      None,
    );

    assert_eq!(rect, Rect::from_xy(0, 0, 300, 800));
  }

  #[test]
  fn clamps_size_to_area() {
    let area = Rect::from_xy(0, 0, 1000, 800);
    let rect = scratchpad_rect(
      ScratchpadPosition::Right,
      &length("5000px"),
      &length("150%"),
      &length("20px"),
      &area,
      None,
      None,
    );

    assert_eq!(rect, Rect::from_xy(20, 20, 960, 760));
  }

  #[test]
  fn finds_entries_by_name_and_window() {
    let mut scratchpads = Scratchpads::default();
    let named = entry(Some("term"));
    let unnamed = entry(None);
    scratchpads.insert(named.clone());
    scratchpads.insert(unnamed.clone());

    assert_eq!(
      scratchpads.by_name("term").map(|entry| entry.window_id),
      Some(named.window_id)
    );
    assert!(scratchpads.by_name("notes").is_none());
    assert!(scratchpads.by_window_id(unnamed.window_id).is_some());
  }

  #[test]
  fn insert_displaces_entry_with_same_name() {
    let mut scratchpads = Scratchpads::default();
    let first = entry(Some("term"));
    let second = entry(Some("term"));

    assert!(scratchpads.insert(first.clone()).is_none());
    let displaced = scratchpads.insert(second.clone());

    assert_eq!(
      displaced.map(|entry| entry.window_id),
      Some(first.window_id)
    );
    assert_eq!(scratchpads.entries().len(), 1);
    assert_eq!(
      scratchpads.by_name("term").map(|entry| entry.window_id),
      Some(second.window_id)
    );
  }

  #[test]
  fn insert_replaces_entry_of_same_window() {
    let mut scratchpads = Scratchpads::default();
    let mut window = entry(None);
    scratchpads.insert(window.clone());

    window.name = Some("term".to_string());
    assert!(scratchpads.insert(window.clone()).is_none());

    assert_eq!(scratchpads.entries().len(), 1);
    assert!(scratchpads.by_name("term").is_some());
  }

  /// Creates a stash of `count` unnamed windows after a named scratchpad,
  /// all hidden.
  fn stash_of(count: usize) -> (Scratchpads, Vec<Uuid>) {
    let mut scratchpads = Scratchpads::default();
    scratchpads.insert(entry(Some("term")));

    let ids = (0..count)
      .map(|_| {
        let window = entry(None);
        scratchpads.insert(window.clone());
        scratchpads
          .stash(window.window_id, NonTilingWindow::mock().call());
        window.window_id
      })
      .collect();

    (scratchpads, ids)
  }

  /// Gets the stash's windows in order.
  fn stash_order(scratchpads: &Scratchpads) -> Vec<Uuid> {
    scratchpads
      .entries()
      .iter()
      .filter(|entry| entry.name.is_none())
      .map(|entry| entry.window_id)
      .collect()
  }

  #[test]
  fn stash_current_defaults_to_first_window() {
    let (scratchpads, ids) = stash_of(3);
    assert_eq!(scratchpads.stash_current(), Some(ids[0]));

    assert_eq!(Scratchpads::default().stash_current(), None);
  }

  #[test]
  fn hiding_and_showing_keeps_stash_order_and_current() {
    let (mut scratchpads, ids) = stash_of(3);
    scratchpads.set_stash_current(ids[1]);

    // Unlike i3 and sway, toggling doesn't move the window to the back.
    scratchpads.take_stashed(ids[1]);
    scratchpads.stash(ids[1], NonTilingWindow::mock().call());

    assert_eq!(stash_order(&scratchpads), ids);
    assert_eq!(scratchpads.stash_current(), Some(ids[1]));
  }

  #[test]
  fn only_stash_windows_become_current() {
    let (mut scratchpads, ids) = stash_of(2);
    let named = scratchpads.by_name("term").map(|entry| entry.window_id);

    scratchpads.set_stash_current(ids[1]);
    scratchpads.set_stash_current(named.unwrap_or_default());
    scratchpads.set_stash_current(Uuid::new_v4());

    assert_eq!(scratchpads.stash_current(), Some(ids[1]));
  }

  #[test]
  fn steps_through_stash_wrapping_around() {
    let (mut scratchpads, ids) = stash_of(3);

    assert_eq!(scratchpads.stash_neighbor(StashStep::Next), Some(ids[1]));
    assert_eq!(scratchpads.stash_neighbor(StashStep::Prev), Some(ids[2]));

    scratchpads.set_stash_current(ids[2]);
    assert_eq!(scratchpads.stash_neighbor(StashStep::Next), Some(ids[0]));
    assert_eq!(scratchpads.stash_neighbor(StashStep::Prev), Some(ids[1]));
  }

  #[test]
  fn steps_to_itself_with_one_window_and_nowhere_when_empty() {
    let (scratchpads, ids) = stash_of(1);
    assert_eq!(scratchpads.stash_neighbor(StashStep::Next), Some(ids[0]));
    assert_eq!(scratchpads.stash_neighbor(StashStep::Prev), Some(ids[0]));

    let (scratchpads, _) = stash_of(0);
    assert_eq!(scratchpads.stash_neighbor(StashStep::Next), None);
  }

  #[test]
  fn reorders_current_window_past_named_scratchpads() {
    let (mut scratchpads, ids) = stash_of(2);
    // A named scratchpad between the two stash windows doesn't count.
    scratchpads.insert(entry(Some("notes")));
    let third = entry(None);
    scratchpads.insert(third.clone());

    scratchpads.set_stash_current(ids[1]);
    assert!(scratchpads.reorder_stash_current(StashStep::Next));
    assert_eq!(
      stash_order(&scratchpads),
      vec![ids[0], third.window_id, ids[1]]
    );

    // It stays current, and can't move past the end.
    assert_eq!(scratchpads.stash_current(), Some(ids[1]));
    assert!(!scratchpads.reorder_stash_current(StashStep::Next));

    assert!(scratchpads.reorder_stash_current(StashStep::Prev));
    assert!(scratchpads.reorder_stash_current(StashStep::Prev));
    assert!(!scratchpads.reorder_stash_current(StashStep::Prev));
    assert_eq!(
      stash_order(&scratchpads),
      vec![ids[1], ids[0], third.window_id]
    );
  }

  #[test]
  fn reorder_does_nothing_on_empty_stash() {
    let (mut scratchpads, _) = stash_of(0);
    assert!(!scratchpads.reorder_stash_current(StashStep::Next));
  }

  #[test]
  fn removing_current_window_makes_its_successor_current() {
    let (mut scratchpads, ids) = stash_of(3);

    scratchpads.set_stash_current(ids[1]);
    scratchpads.remove(ids[1]);
    assert_eq!(scratchpads.stash_current(), Some(ids[2]));

    // The last one falls back to the one before it.
    scratchpads.remove(ids[2]);
    assert_eq!(scratchpads.stash_current(), Some(ids[0]));
  }

  #[test]
  fn sending_window_again_keeps_its_place() {
    let (mut scratchpads, ids) = stash_of(3);

    scratchpads.insert(ScratchpadEntry::new(
      None,
      ids[0],
      NativeWindow::mock(),
    ));

    assert_eq!(stash_order(&scratchpads), ids);
  }

  #[test]
  fn named_window_sent_to_stash_joins_at_end() {
    let (mut scratchpads, ids) = stash_of(2);
    let term = scratchpads.by_name("term").expect("named entry").window_id;

    scratchpads.insert(ScratchpadEntry::new(
      None,
      term,
      NativeWindow::mock(),
    ));

    assert_eq!(stash_order(&scratchpads), vec![ids[0], ids[1], term]);
  }

  #[test]
  fn named_scratchpad_adopts_hidden_stash_window() {
    let (mut scratchpads, ids) = stash_of(2);
    scratchpads.set_stash_current(ids[0]);

    let stashed = scratchpads
      .by_window_id(ids[0])
      .cloned()
      .expect("stash window");

    assert!(scratchpads
      .insert(ScratchpadEntry {
        name: Some("music".to_string()),
        ..stashed
      })
      .is_none());

    // It stays hidden (to be shown by the toggle), leaves the stash, and
    // the stash moves on to the next window.
    let adopted = scratchpads.by_name("music").expect("adopted");
    assert_eq!(adopted.window_id, ids[0]);
    assert!(adopted.is_stashed());
    assert_eq!(stash_order(&scratchpads), vec![ids[1]]);
    assert_eq!(scratchpads.stash_current(), Some(ids[1]));
  }

  #[test]
  fn removing_invalid_current_window_moves_current_on() {
    let (mut scratchpads, ids) = stash_of(3);
    scratchpads.set_stash_current(ids[1]);

    // Mock windows are never valid, so all hidden ones are removed; the
    // current one moves on each time, ending with none.
    assert_eq!(scratchpads.remove_invalid_stashed().len(), 3);
    assert_eq!(scratchpads.stash_current(), None);
  }

  #[test]
  fn naming_current_window_moves_current_to_its_successor() {
    let (mut scratchpads, ids) = stash_of(2);
    scratchpads.set_stash_current(ids[0]);

    scratchpads.insert(ScratchpadEntry::new(
      Some("notes".to_string()),
      ids[0],
      NativeWindow::mock(),
    ));

    assert_eq!(scratchpads.stash_current(), Some(ids[1]));
    assert_eq!(stash_order(&scratchpads), vec![ids[1]]);
  }

  #[test]
  fn stash_ignores_unknown_window() {
    let mut scratchpads = Scratchpads::default();
    scratchpads.stash(Uuid::new_v4(), NonTilingWindow::mock().call());

    assert!(scratchpads.entries().is_empty());
  }

  #[test]
  fn take_all_stashed_marks_entries_shown() {
    let mut scratchpads = Scratchpads::default();
    let window = entry(Some("term"));
    scratchpads.insert(window.clone());
    scratchpads.stash(window.window_id, NonTilingWindow::mock().call());

    assert_eq!(scratchpads.take_all_stashed().len(), 1);
    assert!(!scratchpads.entries()[0].is_stashed());
  }

  #[test]
  fn forgets_launches_after_timeout() {
    let mut scratchpads = Scratchpads::default();
    let start = Instant::now();
    scratchpads.start_launch("term", start);
    scratchpads.start_launch("notes", start + Duration::from_secs(10));

    assert_eq!(
      scratchpads.pending_launches(start + Duration::from_secs(1)),
      vec!["term".to_string(), "notes".to_string()]
    );
    assert_eq!(
      scratchpads
        .pending_launches(start + LAUNCH_TIMEOUT + Duration::from_secs(1)),
      vec!["notes".to_string()]
    );
    assert_eq!(
      scratchpads.pending_launches(
        start + LAUNCH_TIMEOUT + Duration::from_secs(11)
      ),
      Vec::<String>::new()
    );
  }

  #[test]
  fn expire_launches_returns_and_drops_only_expired() {
    let mut scratchpads = Scratchpads::default();
    let start = Instant::now();
    scratchpads.start_launch("term", start);
    scratchpads.start_launch("notes", start + Duration::from_secs(10));

    let now = start + LAUNCH_TIMEOUT;
    assert_eq!(scratchpads.expire_launches(now), vec!["term".to_string()]);
    assert_eq!(scratchpads.expire_launches(now), Vec::<String>::new());
    assert_eq!(
      scratchpads.pending_launches(now),
      vec!["notes".to_string()]
    );
  }

  #[test]
  fn placement_round_trips_on_same_area() {
    let area = Rect::from_xy(100, 50, 1000, 800);
    let rect = Rect::from_xy(300, 250, 400, 300);
    let placement =
      RelativePlacement::from_rect(&rect, &area).expect("non-empty area");

    assert_eq!(placement.to_rect(&area), rect);
  }

  #[test]
  fn placement_scales_to_other_area() {
    let area = Rect::from_xy(0, 0, 1000, 800);
    let placement = RelativePlacement::from_rect(
      &Rect::from_xy(250, 200, 500, 400),
      &area,
    )
    .expect("non-empty area");

    // A monitor twice as large, to the right of the first.
    let other = Rect::from_xy(1000, 0, 2000, 1600);
    assert_eq!(
      placement.to_rect(&other),
      Rect::from_xy(1500, 400, 1000, 800)
    );
  }

  #[test]
  fn placement_is_kept_inside_area() {
    let area = Rect::from_xy(0, 0, 1000, 800);

    // Partly off the bottom-right edge.
    let off_screen = RelativePlacement::from_rect(
      &Rect::from_xy(900, 700, 400, 300),
      &area,
    )
    .expect("non-empty area");
    assert_eq!(
      off_screen.to_rect(&area),
      Rect::from_xy(600, 500, 400, 300)
    );

    // Larger than the area and off its top-left edge.
    let too_large = RelativePlacement::from_rect(
      &Rect::from_xy(-200, -100, 1500, 1000),
      &area,
    )
    .expect("non-empty area");
    assert_eq!(too_large.to_rect(&area), Rect::from_xy(0, 0, 1000, 800));
  }

  #[test]
  fn placement_of_empty_area_is_none() {
    let rect = Rect::from_xy(0, 0, 100, 100);
    assert!(RelativePlacement::from_rect(
      &rect,
      &Rect::from_xy(0, 0, 0, 800)
    )
    .is_none());
  }

  #[test]
  fn placement_key_uses_name_or_window() {
    let named = entry(Some("term"));
    let unnamed = entry(None);

    assert_eq!(named.placement_key(), PlacementKey::Name("term".into()));
    assert_eq!(
      unnamed.placement_key(),
      PlacementKey::Window(unnamed.window_id)
    );
  }

  #[test]
  fn remove_forgets_placement_of_unnamed_window_only() {
    let mut scratchpads = Scratchpads::default();
    let named = entry(Some("term"));
    let unnamed = entry(None);
    scratchpads.insert(named.clone());
    scratchpads.insert(unnamed.clone());

    let placement = RelativePlacement::from_rect(
      &Rect::from_xy(0, 0, 10, 10),
      &Rect::from_xy(0, 0, 100, 100),
    )
    .expect("non-empty area");
    scratchpads.remember_placement(named.placement_key(), placement);
    scratchpads.remember_placement(unnamed.placement_key(), placement);

    scratchpads.remove(named.window_id);
    scratchpads.remove(unnamed.window_id);

    // A named scratchpad keeps its placement for its next window.
    assert_eq!(
      scratchpads.placement(&named.placement_key()),
      Some(placement)
    );
    assert_eq!(scratchpads.placement(&unnamed.placement_key()), None);
  }

  #[test]
  fn forgets_placements() {
    let mut scratchpads = Scratchpads::default();
    let placement = RelativePlacement::from_rect(
      &Rect::from_xy(0, 0, 10, 10),
      &Rect::from_xy(0, 0, 100, 100),
    )
    .expect("non-empty area");
    let term = PlacementKey::Name("term".into());
    let notes = PlacementKey::Name("notes".into());
    scratchpads.remember_placement(term.clone(), placement);
    scratchpads.remember_placement(notes.clone(), placement);

    assert!(scratchpads.forget_placement(&term));
    assert!(!scratchpads.forget_placement(&term));
    assert!(scratchpads.placement(&notes).is_some());

    scratchpads.forget_all_placements();
    assert!(scratchpads.placement(&notes).is_none());
  }

  #[test]
  fn docks_from_center_to_each_edge() {
    use ScratchpadPosition::{Bottom, Center, Left, Right, Top};

    assert_eq!(dock_position(Center, &Direction::Left), Left);
    assert_eq!(dock_position(Center, &Direction::Right), Right);
    assert_eq!(dock_position(Center, &Direction::Up), Top);
    assert_eq!(dock_position(Center, &Direction::Down), Bottom);
  }

  #[test]
  fn docks_back_to_center_from_opposite_edge() {
    use ScratchpadPosition::{Bottom, Center, Left, Right, Top};

    assert_eq!(dock_position(Left, &Direction::Right), Center);
    assert_eq!(dock_position(Right, &Direction::Left), Center);
    assert_eq!(dock_position(Top, &Direction::Down), Center);
    assert_eq!(dock_position(Bottom, &Direction::Up), Center);
  }

  #[test]
  fn docks_to_other_edges_directly() {
    use ScratchpadPosition::{Bottom, Left, Right, Top};

    // Same direction keeps the edge.
    assert_eq!(dock_position(Left, &Direction::Left), Left);
    // Perpendicular directions dock to that edge.
    assert_eq!(dock_position(Left, &Direction::Up), Top);
    assert_eq!(dock_position(Bottom, &Direction::Right), Right);
    assert_eq!(dock_position(Top, &Direction::Left), Left);
  }

  #[test]
  fn docks_free_scratchpad() {
    assert_eq!(
      dock_action(None, None, &Direction::Left),
      DockAction::DockTo(ScratchpadPosition::Left)
    );
  }

  #[test]
  fn undocks_to_the_center() {
    let dock = Dock {
      edge: ScratchpadPosition::Left,
    };

    // Wherever it was before it was docked.
    assert_eq!(
      dock_action(Some(dock), None, &Direction::Right),
      DockAction::Center
    );

    // Other directions dock it to another edge.
    assert_eq!(
      dock_action(Some(dock), None, &Direction::Up),
      DockAction::DockTo(ScratchpadPosition::Top)
    );
  }

  #[test]
  fn scratchpad_at_configured_edge_counts_as_docked_there() {
    use ScratchpadPosition::{Bottom, Left};

    // The opposite direction centers it.
    assert_eq!(
      dock_action(None, Some(Bottom), &Direction::Up),
      DockAction::Center
    );
    assert_eq!(
      dock_action(None, Some(Bottom), &Direction::Left),
      DockAction::DockTo(Left)
    );
  }

  #[test]
  fn moved_scratchpad_docks_from_the_center() {
    // Once moved (no configured edge), up docks to the top rather than
    // undocking from its configured bottom edge.
    assert_eq!(
      dock_action(None, None, &Direction::Up),
      DockAction::DockTo(ScratchpadPosition::Top)
    );
  }

  #[test]
  fn hiding_unnamed_window_keeps_its_placement() {
    let area = Rect::from_xy(0, 0, 1000, 1000);
    let placement =
      RelativePlacement::from_rect(&Rect::from_xy(0, 0, 300, 1000), &area)
        .expect("non-empty area");

    let mut scratchpads = Scratchpads::default();
    let unnamed = entry(None);
    let key = unnamed.placement_key();
    let dock = Dock {
      edge: ScratchpadPosition::Left,
    };

    scratchpads.insert(unnamed.clone());
    scratchpads.remember_placement(key.clone(), placement);
    scratchpads.set_dock(key.clone(), dock);

    scratchpads.stash(unnamed.window_id, NonTilingWindow::mock().call());

    assert_eq!(scratchpads.placement(&key), Some(placement));
    assert_eq!(scratchpads.dock(&key), Some(dock));
  }

  #[test]
  fn forgets_docks_with_placements() {
    let dock = Dock {
      edge: ScratchpadPosition::Top,
    };

    let mut scratchpads = Scratchpads::default();
    let named = entry(Some("term"));
    let unnamed = entry(None);
    scratchpads.insert(named.clone());
    scratchpads.insert(unnamed.clone());
    scratchpads.set_dock(named.placement_key(), dock);
    scratchpads.set_dock(unnamed.placement_key(), dock);

    // An unnamed window's dock goes with its entry.
    scratchpads.remove(unnamed.window_id);
    assert_eq!(scratchpads.dock(&unnamed.placement_key()), None);

    // `reset-scratchpad` forgets it.
    scratchpads.forget_placement(&named.placement_key());
    assert_eq!(scratchpads.dock(&named.placement_key()), None);

    // Reloading the config forgets all of them.
    scratchpads.set_dock(named.placement_key(), dock);
    scratchpads.forget_all_placements();
    assert_eq!(scratchpads.dock(&named.placement_key()), None);

    // Undocking returns the dock once.
    scratchpads.set_dock(named.placement_key(), dock);
    assert_eq!(scratchpads.undock(&named.placement_key()), Some(dock));
    assert_eq!(scratchpads.undock(&named.placement_key()), None);
  }

  #[test]
  fn released_window_is_remembered_until_inserted_again() {
    let mut scratchpads = Scratchpads::default();
    let window = entry(Some("term"));
    scratchpads.insert(window.clone());
    scratchpads.remove(window.window_id);
    scratchpads.mark_released(window.window_id);

    assert!(scratchpads.is_released(window.window_id));

    // `send-to-scratchpad` makes it a scratchpad again.
    scratchpads.insert(window.clone());
    assert!(!scratchpads.is_released(window.window_id));
  }

  #[test]
  fn forgets_released_windows_that_are_gone() {
    let mut scratchpads = Scratchpads::default();
    let kept = Uuid::new_v4();
    let gone = Uuid::new_v4();
    scratchpads.mark_released(kept);
    scratchpads.mark_released(gone);

    scratchpads.retain_released(|window_id| window_id == kept);

    assert!(scratchpads.is_released(kept));
    assert!(!scratchpads.is_released(gone));
  }

  #[test]
  fn insert_clears_pending_launch_of_name() {
    let mut scratchpads = Scratchpads::default();
    let now = Instant::now();
    scratchpads.start_launch("term", now);
    scratchpads.insert(entry(Some("term")));

    assert_eq!(scratchpads.pending_launches(now), Vec::<String>::new());
  }

  /// Workspace used by the resize tests.
  const AREA: Rect = Rect {
    left: 0,
    top: 0,
    right: 1000,
    bottom: 800,
  };

  /// Resizes `current` by the default step of 5%, without margin or
  /// scaling.
  fn resize(
    current: &Rect,
    anchor: ResizeAnchor,
    change: SizeChange,
  ) -> Rect {
    resized_scratchpad_rect(
      &ScratchpadFrame::at(current.clone()),
      anchor,
      change,
      &length("5%"),
      &length("0px"),
      &AREA,
      None,
    )
  }

  #[test]
  fn resizes_centered_scratchpad_around_its_center() {
    let at = ResizeAnchor::At(ScratchpadPosition::Center);
    let current = default_rect(ScratchpadPosition::Center);

    // 5% of 1000x800 is 50x40.
    assert_eq!(
      resize(&current, at, SizeChange::Grow),
      Rect::from_xy(125, 100, 750, 600)
    );
    assert_eq!(
      resize(&current, at, SizeChange::Shrink),
      Rect::from_xy(175, 140, 650, 520)
    );
  }

  #[test]
  fn resizes_sidebars_in_width_only_against_their_edge() {
    use ScratchpadPosition::{Left, Right};

    let left = default_rect(Left);
    assert_eq!(
      resize(&left, ResizeAnchor::At(Left), SizeChange::Grow),
      Rect::from_xy(0, 0, 350, 800)
    );
    assert_eq!(
      resize(&left, ResizeAnchor::At(Left), SizeChange::Shrink),
      Rect::from_xy(0, 0, 250, 800)
    );

    let right = default_rect(Right);
    assert_eq!(
      resize(&right, ResizeAnchor::At(Right), SizeChange::Grow),
      Rect::from_xy(650, 0, 350, 800)
    );
    assert_eq!(
      resize(&right, ResizeAnchor::At(Right), SizeChange::Shrink),
      Rect::from_xy(750, 0, 250, 800)
    );
  }

  #[test]
  fn resizes_bars_in_height_only_against_their_edge() {
    use ScratchpadPosition::{Bottom, Top};

    let top = default_rect(Top);
    assert_eq!(
      resize(&top, ResizeAnchor::At(Top), SizeChange::Grow),
      Rect::from_xy(0, 0, 1000, 360)
    );
    assert_eq!(
      resize(&top, ResizeAnchor::At(Top), SizeChange::Shrink),
      Rect::from_xy(0, 0, 1000, 280)
    );

    let bottom = default_rect(Bottom);
    assert_eq!(
      resize(&bottom, ResizeAnchor::At(Bottom), SizeChange::Grow),
      Rect::from_xy(0, 440, 1000, 360)
    );
    assert_eq!(
      resize(&bottom, ResizeAnchor::At(Bottom), SizeChange::Shrink),
      Rect::from_xy(0, 520, 1000, 280)
    );
  }

  #[test]
  fn resizes_free_scratchpad_around_its_center() {
    let current = Rect::from_xy(100, 100, 400, 300);

    assert_eq!(
      resize(&current, ResizeAnchor::Free, SizeChange::Grow),
      Rect::from_xy(75, 80, 450, 340)
    );
    assert_eq!(
      resize(&current, ResizeAnchor::Free, SizeChange::Shrink),
      Rect::from_xy(125, 120, 350, 260)
    );
  }

  #[test]
  fn keeps_grown_free_scratchpad_inside_workspace() {
    assert_eq!(
      resize(
        &Rect::from_xy(0, 0, 400, 300),
        ResizeAnchor::Free,
        SizeChange::Grow
      ),
      Rect::from_xy(0, 0, 450, 340)
    );
    assert_eq!(
      resize(
        &Rect::from_xy(600, 500, 400, 300),
        ResizeAnchor::Free,
        SizeChange::Grow
      ),
      Rect::from_xy(550, 460, 450, 340)
    );
  }

  #[test]
  fn resizes_docked_scratchpad_flush_inside_margin() {
    use ScratchpadPosition::Right;

    let margin = length("10px");
    let (width, height) = Right.default_size();
    let current =
      scratchpad_rect(Right, &width, &height, &margin, &AREA, None, None);

    // The inner area is 980x780 at (10, 10).
    assert_eq!(current, Rect::from_xy(696, 10, 294, 780));

    let grown = resized_scratchpad_rect(
      &ScratchpadFrame::at(current),
      ResizeAnchor::At(Right),
      SizeChange::Grow,
      &length("5%"),
      &margin,
      &AREA,
      None,
    );

    assert_eq!(grown, Rect::from_xy(646, 10, 344, 780));
  }

  #[test]
  fn never_grows_beyond_workspace_minus_margins() {
    let center = ResizeAnchor::At(ScratchpadPosition::Center);

    assert_eq!(
      resize(&AREA, center, SizeChange::Grow),
      Rect::from_xy(0, 0, 1000, 800)
    );

    let grown = resized_scratchpad_rect(
      &ScratchpadFrame::at(Rect::from_xy(30, 30, 940, 740)),
      center,
      SizeChange::Grow,
      &length("5%"),
      &length("20px"),
      &AREA,
      None,
    );
    assert_eq!(grown, Rect::from_xy(20, 20, 960, 760));
  }

  #[test]
  fn never_shrinks_below_minimum() {
    use ScratchpadPosition::{Left, Top};

    // 10% of 1000 and 100px are both 100.
    assert_eq!(
      resize(
        &Rect::from_xy(0, 0, 120, 800),
        ResizeAnchor::At(Left),
        SizeChange::Shrink
      ),
      Rect::from_xy(0, 0, 100, 800)
    );

    // Already below the minimum, shrinking doesn't make it larger, and
    // growing makes it at least the minimum.
    let small = Rect::from_xy(0, 0, 1000, 30);
    assert_eq!(
      resize(&small, ResizeAnchor::At(Top), SizeChange::Shrink),
      small
    );
    assert_eq!(
      resize(&small, ResizeAnchor::At(Top), SizeChange::Grow),
      Rect::from_xy(0, 0, 1000, 100)
    );
  }

  #[test]
  fn minimum_is_a_fraction_of_large_workspaces() {
    let area = Rect::from_xy(0, 0, 3000, 2000);

    let shrunk = resized_scratchpad_rect(
      &ScratchpadFrame::at(Rect::from_xy(0, 0, 320, 2000)),
      ResizeAnchor::At(ScratchpadPosition::Left),
      SizeChange::Shrink,
      &length("5%"),
      &length("0px"),
      &area,
      None,
    );

    // 10% of 3000 is more than 100px.
    assert_eq!(shrunk, Rect::from_xy(0, 0, 300, 2000));
  }

  #[test]
  fn scales_pixel_step_and_minimum() {
    let center = ResizeAnchor::At(ScratchpadPosition::Center);
    let current = default_rect(ScratchpadPosition::Center);

    let grown = resized_scratchpad_rect(
      &ScratchpadFrame::at(current),
      center,
      SizeChange::Grow,
      &length("40px"),
      &length("0px"),
      &AREA,
      Some(1.5),
    );
    assert_eq!(grown, Rect::from_xy(120, 90, 760, 620));

    // At a scale of 2, the minimum is 200px rather than 10%.
    let left = ResizeAnchor::At(ScratchpadPosition::Left);
    let shrunk = resized_scratchpad_rect(
      &ScratchpadFrame::at(Rect::from_xy(0, 0, 230, 800)),
      left,
      SizeChange::Shrink,
      &length("50px"),
      &length("0px"),
      &AREA,
      Some(2.0),
    );
    assert_eq!(shrunk, Rect::from_xy(0, 0, 200, 800));
  }

  #[test]
  fn resizes_by_percentage_of_each_axis() {
    let grown = resized_scratchpad_rect(
      &ScratchpadFrame::at(default_rect(ScratchpadPosition::Center)),
      ResizeAnchor::Free,
      SizeChange::Grow,
      &length("10%"),
      &length("0px"),
      &AREA,
      None,
    );

    // 10% of 1000x800 is 100x80.
    assert_eq!(grown, Rect::from_xy(100, 80, 800, 640));
  }

  #[test]
  fn resize_anchor_prefers_dock_over_configured_position() {
    use ScratchpadPosition::{Bottom, Center, Left};

    let dock = Dock { edge: Left };

    assert_eq!(
      resize_anchor(Some(dock), Some(Bottom)),
      ResizeAnchor::At(Left)
    );
    assert_eq!(
      resize_anchor(None, Some(Bottom)),
      ResizeAnchor::At(Bottom)
    );
    assert_eq!(
      resize_anchor(None, Some(Center)),
      ResizeAnchor::At(Center)
    );
    assert_eq!(resize_anchor(None, None), ResizeAnchor::Free);
  }

  #[test]
  fn resized_size_places_scratchpad_again_on_any_workspace() {
    use ScratchpadPosition::Right;

    let margin = length("10px");
    let (width, height) = Right.default_size();
    let resized = Rect::from_xy(646, 10, 344, 780);
    let inner = inner_area(&margin, &AREA, None);
    let size =
      ResizedSize::from_rect(&resized, &inner, ResizeAnchor::At(Right))
        .expect("non-empty area");

    // Only the width was resized; the height stays the default.
    assert_eq!(size.height, None);
    assert_eq!(
      scratchpad_rect(
        Right,
        &width,
        &height,
        &margin,
        &AREA,
        None,
        Some(size)
      ),
      resized
    );

    // On a larger monitor, it keeps its share of the inner area.
    let other = Rect::from_xy(1000, 0, 2000, 1600);
    assert_eq!(
      scratchpad_rect(
        Right,
        &width,
        &height,
        &margin,
        &other,
        None,
        Some(size)
      ),
      Rect::from_xy(2295, 10, 695, 1580)
    );
  }

  /// Gets a size resized along the given axes.
  fn size(width: Option<f32>, height: Option<f32>) -> ResizedSize {
    ResizedSize { width, height }
  }

  #[test]
  fn remembers_size_per_position() {
    use ScratchpadPosition::{Center, Left, Right};

    let mut scratchpads = Scratchpads::default();
    let key = PlacementKey::Name("term".into());
    scratchpads.remember_size(key.clone(), Left, size(Some(0.4), None));

    assert_eq!(
      scratchpads.resized_size(&key, Left),
      Some(size(Some(0.4), None))
    );
    assert_eq!(scratchpads.resized_size(&key, Right), None);
    assert_eq!(
      scratchpads.resized_size(&PlacementKey::Name("notes".into()), Left),
      None
    );

    // Later resizes merge with the earlier ones.
    scratchpads.remember_size(key.clone(), Center, size(Some(0.5), None));
    scratchpads.remember_size(key.clone(), Center, size(None, Some(0.6)));
    assert_eq!(
      scratchpads.resized_size(&key, Center),
      Some(size(Some(0.5), Some(0.6)))
    );
  }

  #[test]
  fn forgets_sizes_with_placements() {
    use ScratchpadPosition::{Left, Top};

    let mut scratchpads = Scratchpads::default();
    let named = entry(Some("term"));
    let unnamed = entry(None);
    scratchpads.insert(named.clone());
    scratchpads.insert(unnamed.clone());

    let width = size(Some(0.4), None);
    scratchpads.remember_size(named.placement_key(), Left, width);
    scratchpads.remember_size(named.placement_key(), Top, width);
    scratchpads.remember_size(unnamed.placement_key(), Left, width);

    // Hiding keeps them.
    scratchpads.stash(named.window_id, NonTilingWindow::mock().call());
    assert!(scratchpads
      .resized_size(&named.placement_key(), Left)
      .is_some());

    // An unnamed window's sizes go with its entry; a named scratchpad
    // keeps them for its next window.
    scratchpads.remove(unnamed.window_id);
    scratchpads.remove(named.window_id);
    assert_eq!(
      scratchpads.resized_size(&unnamed.placement_key(), Left),
      None
    );
    assert!(scratchpads
      .resized_size(&named.placement_key(), Left)
      .is_some());

    // `reset-scratchpad` forgets all of its positions.
    scratchpads.forget_placement(&named.placement_key());
    assert_eq!(
      scratchpads.resized_size(&named.placement_key(), Left),
      None
    );
    assert_eq!(
      scratchpads.resized_size(&named.placement_key(), Top),
      None
    );

    // Reloading the config forgets all of them.
    scratchpads.remember_size(named.placement_key(), Left, width);
    scratchpads.forget_all_placements();
    assert_eq!(
      scratchpads.resized_size(&named.placement_key(), Left),
      None
    );
  }

  #[test]
  fn frame_maps_native_offsets_onto_placement() {
    // Shadows add 7px on the left, right and bottom.
    let frame = ScratchpadFrame::new(
      Rect::from_xy(750, 0, 250, 800),
      &Rect::from_ltrb(743, 0, 1007, 807),
      &Rect::from_ltrb(743, 0, 1057, 807),
    );

    assert_eq!(frame.actual, Rect::from_xy(750, 0, 300, 800));
  }

  /// A right sidebar placed 250px wide whose app kept its left edge and
  /// its minimum width of 300px.
  fn refused_right_sidebar() -> ScratchpadFrame {
    ScratchpadFrame {
      placed: Rect::from_xy(750, 0, 250, 800),
      actual: Rect::from_xy(750, 0, 300, 800),
    }
  }

  #[test]
  fn refused_shrink_keeps_real_size_flush_to_edge() {
    let right = ResizeAnchor::At(ScratchpadPosition::Right);

    let shrunk = resized_scratchpad_rect(
      &refused_right_sidebar(),
      right,
      SizeChange::Shrink,
      &length("5%"),
      &length("0px"),
      &AREA,
      None,
    );

    // It goes back against the edge at its real width, rather than
    // further below its minimum.
    assert_eq!(shrunk, Rect::from_xy(700, 0, 300, 800));
  }

  #[test]
  fn grows_from_real_size_after_refused_shrink() {
    let grown = resized_scratchpad_rect(
      &refused_right_sidebar(),
      ResizeAnchor::At(ScratchpadPosition::Right),
      SizeChange::Grow,
      &length("5%"),
      &length("0px"),
      &AREA,
      None,
    );

    assert_eq!(grown, Rect::from_xy(650, 0, 350, 800));
  }

  #[test]
  fn ignores_rounding_differences_of_real_frame() {
    let frame = ScratchpadFrame {
      placed: Rect::from_xy(700, 0, 300, 800),
      actual: Rect::from_xy(699, 0, 301, 800),
    };

    let shrunk = resized_scratchpad_rect(
      &frame,
      ResizeAnchor::At(ScratchpadPosition::Right),
      SizeChange::Shrink,
      &length("5%"),
      &length("0px"),
      &AREA,
      None,
    );

    assert_eq!(shrunk, Rect::from_xy(750, 0, 250, 800));
  }

  #[test]
  fn resizes_free_scratchpad_around_its_real_center() {
    // The app moved itself since it was placed.
    let frame = ScratchpadFrame {
      placed: Rect::from_xy(100, 100, 400, 300),
      actual: Rect::from_xy(200, 100, 400, 300),
    };

    let grown = resized_scratchpad_rect(
      &frame,
      ResizeAnchor::Free,
      SizeChange::Grow,
      &length("5%"),
      &length("0px"),
      &AREA,
      None,
    );

    assert_eq!(grown, Rect::from_xy(175, 80, 450, 340));
  }

  #[test]
  fn keeps_free_scratchpad_inside_margins() {
    let grown = resized_scratchpad_rect(
      &ScratchpadFrame::at(Rect::from_xy(0, 0, 400, 300)),
      ResizeAnchor::Free,
      SizeChange::Grow,
      &length("5%"),
      &length("20px"),
      &AREA,
      None,
    );

    assert_eq!(grown, Rect::from_xy(20, 20, 450, 340));
  }

  #[test]
  fn resizes_axes_by_position() {
    use ScratchpadPosition::{Bottom, Center, Left, Right, Top};

    assert_eq!(ResizeAnchor::At(Center).axes(), (true, true));
    assert_eq!(ResizeAnchor::Free.axes(), (true, true));
    assert_eq!(ResizeAnchor::At(Left).axes(), (true, false));
    assert_eq!(ResizeAnchor::At(Right).axes(), (true, false));
    assert_eq!(ResizeAnchor::At(Top).axes(), (false, true));
    assert_eq!(ResizeAnchor::At(Bottom).axes(), (false, true));
  }
}
