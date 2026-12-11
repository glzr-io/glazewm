// LINT: Reveals are only animated on Windows.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use uuid::Uuid;
use wm_common::ScratchpadPosition;

use super::SlideSide;

/// A hidden scratchpad window being shown, which slides in from the edge
/// that it's shown at (`animations.scratchpad`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScratchpadReveal {
  /// ID of the scratchpad window.
  pub window_id: Uuid,

  /// Side that the window slides in from.
  pub side: SlideSide,
}

impl ScratchpadReveal {
  /// Creates a reveal for a scratchpad at the given position. Bars and
  /// sidebars slide in from their edge, and centered scratchpads drop in
  /// from above.
  #[must_use]
  pub fn new(window_id: Uuid, position: ScratchpadPosition) -> Self {
    let side = match position {
      ScratchpadPosition::Center | ScratchpadPosition::Top => {
        SlideSide::Top
      }
      ScratchpadPosition::Bottom => SlideSide::Bottom,
      ScratchpadPosition::Left => SlideSide::Left,
      ScratchpadPosition::Right => SlideSide::Right,
    };

    Self { window_id, side }
  }
}

#[cfg(test)]
mod tests {
  use uuid::Uuid;
  use wm_common::ScratchpadPosition;

  use super::ScratchpadReveal;
  use crate::animations::SlideSide;

  #[test]
  fn slides_in_from_the_edge_of_the_position() {
    let side =
      |position| ScratchpadReveal::new(Uuid::new_v4(), position).side;

    assert_eq!(side(ScratchpadPosition::Center), SlideSide::Top);
    assert_eq!(side(ScratchpadPosition::Top), SlideSide::Top);
    assert_eq!(side(ScratchpadPosition::Bottom), SlideSide::Bottom);
    assert_eq!(side(ScratchpadPosition::Left), SlideSide::Left);
    assert_eq!(side(ScratchpadPosition::Right), SlideSide::Right);
  }
}
