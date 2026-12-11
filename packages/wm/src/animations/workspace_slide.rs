// LINT: Slides are only animated on Windows.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use uuid::Uuid;
use wm_platform::Rect;

/// Share of the workspace's width (or height, for vertical slides) that
/// windows of a newly displayed workspace slide in from. Kept short so
/// that switching still feels instant.
const SLIDE_DISTANCE_RATIO: f32 = 0.1;

/// Side of the workspace that a window slides in from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlideSide {
  Left,
  Right,
  Top,
  Bottom,
}

/// A workspace switch whose newly displayed windows slide in.
#[derive(Clone, Debug)]
pub struct WorkspaceSlide {
  /// ID of the workspace being displayed.
  pub workspace_id: Uuid,

  /// `1` if the workspace comes after the previously displayed one (its
  /// windows slide in from the right), `-1` if it comes before (from the
  /// left).
  pub direction: i32,
}

impl WorkspaceSlide {
  /// Creates a slide for switching from the workspace at `from_index` to
  /// the workspace at `to_index`, as ordered in the user config.
  ///
  /// Returns `None` if the order of either workspace is unknown or they
  /// are the same.
  #[must_use]
  pub fn new(
    workspace_id: Uuid,
    from_index: Option<usize>,
    to_index: Option<usize>,
  ) -> Option<Self> {
    let direction = match from_index?.cmp(&to_index?) {
      std::cmp::Ordering::Less => 1,
      std::cmp::Ordering::Greater => -1,
      std::cmp::Ordering::Equal => return None,
    };

    Some(Self {
      workspace_id,
      direction,
    })
  }

  /// Gets the side that the workspace's windows slide in from, which is
  /// the side of the switch.
  #[must_use]
  pub fn side(&self) -> SlideSide {
    if self.direction > 0 {
      SlideSide::Right
    } else {
      SlideSide::Left
    }
  }
}

/// Gets the frame that a window slides in from, given its target frame,
/// the side it slides in from, and the size of its workspace.
///
/// The window is offset from its target by a share of the workspace's
/// width (or height, for the top and bottom sides).
#[must_use]
pub fn slide_start_frame(
  target: &Rect,
  side: SlideSide,
  workspace_width: i32,
  workspace_height: i32,
) -> Rect {
  #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
  let distance =
    |length: i32| (length as f32 * SLIDE_DISTANCE_RATIO).round() as i32;

  let (offset_x, offset_y) = match side {
    SlideSide::Left => (-distance(workspace_width), 0),
    SlideSide::Right => (distance(workspace_width), 0),
    SlideSide::Top => (0, -distance(workspace_height)),
    SlideSide::Bottom => (0, distance(workspace_height)),
  };

  Rect::from_xy(
    target.x() + offset_x,
    target.y() + offset_y,
    target.width(),
    target.height(),
  )
}

#[cfg(test)]
mod tests {
  use uuid::Uuid;
  use wm_platform::Rect;

  use super::{slide_start_frame, SlideSide, WorkspaceSlide};

  #[test]
  fn slides_in_from_the_side_of_the_switch() {
    let next = WorkspaceSlide::new(Uuid::new_v4(), Some(0), Some(2))
      .expect("slide to a later workspace");
    assert_eq!(next.side(), SlideSide::Right);

    let prev = WorkspaceSlide::new(Uuid::new_v4(), Some(3), Some(1))
      .expect("slide to an earlier workspace");
    assert_eq!(prev.side(), SlideSide::Left);
  }

  #[test]
  fn offsets_start_frame_toward_the_side() {
    let target = Rect::from_xy(100, 50, 800, 600);
    let frame = |side| slide_start_frame(&target, side, 1920, 1080);

    assert_eq!(frame(SlideSide::Right), Rect::from_xy(292, 50, 800, 600));
    assert_eq!(frame(SlideSide::Left), Rect::from_xy(-92, 50, 800, 600));
    assert_eq!(
      frame(SlideSide::Bottom),
      Rect::from_xy(100, 158, 800, 600)
    );
    assert_eq!(frame(SlideSide::Top), Rect::from_xy(100, -58, 800, 600));
  }

  #[test]
  fn skips_unknown_or_same_workspace() {
    assert!(WorkspaceSlide::new(Uuid::new_v4(), None, Some(1)).is_none());
    assert!(WorkspaceSlide::new(Uuid::new_v4(), Some(1), None).is_none());
    assert!(
      WorkspaceSlide::new(Uuid::new_v4(), Some(1), Some(1)).is_none()
    );
  }
}
