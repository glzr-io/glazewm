use std::{
  collections::{HashMap, HashSet},
  time::{Duration, Instant},
};

use uuid::Uuid;
use wm_common::{InvokeScratchpadStep, ScratchpadPosition};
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

/// A scratchpad docked to an edge of the workspace with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
  /// The edge it's docked to (never `Center`).
  pub edge: ScratchpadPosition,

  /// Where it was before it was docked, to go back to when undocked.
  pub undocked: Option<RelativePlacement>,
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

  /// Windows that stopped being scratchpads because the user placed them
  /// (see `release_scratchpad`). They aren't adopted by named scratchpads
  /// again, so that the user's window stays where they put it.
  released: HashSet<Uuid>,
}

impl Scratchpads {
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

  /// Forgets the placement and dock of an unnamed scratchpad window.
  fn forget_window_placement(&mut self, window_id: Uuid) {
    let key = PlacementKey::Window(window_id);
    self.placements.remove(&key);
    self.docks.remove(&key);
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

  /// Forgets the placement remembered for the given key, and its dock.
  ///
  /// Returns whether a placement was remembered.
  pub fn forget_placement(&mut self, key: &PlacementKey) -> bool {
    self.docks.remove(key);
    self.placements.remove(key).is_some()
  }

  /// Forgets all remembered placements and docks, e.g. when the config
  /// is reloaded.
  pub fn forget_all_placements(&mut self) {
    self.placements.clear();
    self.docks.clear();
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
  DockTo {
    edge: ScratchpadPosition,
    undocked: UndockedPlacement,
  },

  /// Take it off its edge, back to the given placement, or else to the
  /// center at the default size.
  Undock { to: Option<RelativePlacement> },
}

/// Where a scratchpad goes back to once it's taken off an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UndockedPlacement {
  /// Its current placement, since it isn't docked to an edge yet.
  Current,

  /// The placement it had before it was first docked, when it's docked
  /// from one edge to another.
  Kept(Option<RelativePlacement>),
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

  let position = dock_position(current, direction);

  if position == ScratchpadPosition::Center {
    return DockAction::Undock {
      to: dock.and_then(|dock| dock.undocked),
    };
  }

  let undocked = match dock {
    Some(dock) => UndockedPlacement::Kept(dock.undocked),
    None if current == ScratchpadPosition::Center => {
      UndockedPlacement::Current
    }
    // At its configured edge, it has no other placement to go back to.
    None => UndockedPlacement::Kept(None),
  };

  DockAction::DockTo {
    edge: position,
    undocked,
  }
}

/// Gets where a scratchpad is shown within the given area (the
/// workspace, inside its outer gaps).
///
/// The size is clamped to the area minus the margins, and the scratchpad
/// is centered along the edge that it's docked to.
#[must_use]
pub fn scratchpad_rect(
  position: ScratchpadPosition,
  width: &LengthValue,
  height: &LengthValue,
  margin: &LengthValue,
  area: &Rect,
  scale_factor: Option<f32>,
) -> Rect {
  let margin_x = margin.to_px(area.width(), scale_factor).max(0);
  let margin_y = margin.to_px(area.height(), scale_factor).max(0);

  let inner = Rect::from_ltrb(
    area.left + margin_x,
    area.top + margin_y,
    (area.right - margin_x).max(area.left + margin_x + 1),
    (area.bottom - margin_y).max(area.top + margin_y + 1),
  );

  let width = width
    .to_px(inner.width(), scale_factor)
    .clamp(1, inner.width());
  let height = height
    .to_px(inner.height(), scale_factor)
    .clamp(1, inner.height());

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
    dock_action, dock_position, scratchpad_rect, Dock, DockAction,
    PlacementKey, RelativePlacement, ScratchpadEntry, Scratchpads,
    StashStep, UndockedPlacement, LAUNCH_TIMEOUT,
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
    scratchpad_rect(position, &width, &height, &length("0px"), &area, None)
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
  fn docks_free_scratchpad_saving_its_placement() {
    use ScratchpadPosition::Left;

    assert_eq!(
      dock_action(None, None, &Direction::Left),
      DockAction::DockTo {
        edge: Left,
        undocked: UndockedPlacement::Current,
      }
    );
  }

  #[test]
  fn undocks_back_to_saved_placement() {
    let area = Rect::from_xy(0, 0, 1000, 1000);
    let saved = RelativePlacement::from_rect(
      &Rect::from_xy(250, 250, 500, 500),
      &area,
    )
    .expect("non-empty area");

    let dock = Dock {
      edge: ScratchpadPosition::Left,
      undocked: Some(saved),
    };

    assert_eq!(
      dock_action(Some(dock), None, &Direction::Right),
      DockAction::Undock { to: Some(saved) }
    );

    // Docking to another edge keeps the placement from before the first
    // dock.
    assert_eq!(
      dock_action(Some(dock), None, &Direction::Up),
      DockAction::DockTo {
        edge: ScratchpadPosition::Top,
        undocked: UndockedPlacement::Kept(Some(saved)),
      }
    );
  }

  #[test]
  fn scratchpad_at_configured_edge_counts_as_docked_there() {
    use ScratchpadPosition::{Bottom, Left};

    // The opposite direction centers it at the default size.
    assert_eq!(
      dock_action(None, Some(Bottom), &Direction::Up),
      DockAction::Undock { to: None }
    );

    // Docked elsewhere, its configured spot isn't saved as the placement
    // to go back to, so the opposite direction centers it too.
    let action = dock_action(None, Some(Bottom), &Direction::Left);
    assert_eq!(
      action,
      DockAction::DockTo {
        edge: Left,
        undocked: UndockedPlacement::Kept(None),
      }
    );

    let dock = Dock {
      edge: Left,
      undocked: None,
    };
    assert_eq!(
      dock_action(Some(dock), None, &Direction::Right),
      DockAction::Undock { to: None }
    );
  }

  #[test]
  fn moved_scratchpad_docks_from_the_center() {
    use ScratchpadPosition::Top;

    // Once moved (no configured edge), up docks to the top rather than
    // undocking from its configured bottom edge.
    assert_eq!(
      dock_action(None, None, &Direction::Up),
      DockAction::DockTo {
        edge: Top,
        undocked: UndockedPlacement::Current,
      }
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
      undocked: Some(placement),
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
      undocked: None,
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
}
