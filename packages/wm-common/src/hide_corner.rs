use wm_platform::Rect;

/// Represents the corner of a monitor that a window should be hidden in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HideCorner {
  BottomLeft,
  BottomRight,
}

impl HideCorner {
  /// Width in pixels of the part of a hidden window that stays within
  /// the monitor's working area.
  const VISIBLE_SLIVER: i32 = 1;

  /// Gets the frame that hides a window with the given frame in this
  /// corner of a monitor's working area.
  ///
  /// The window keeps its size and is moved almost entirely outside the
  /// working area, with a 1px sliver left inside it.
  #[must_use]
  pub fn hidden_frame(&self, working_area: &Rect, frame: &Rect) -> Rect {
    let position_y = working_area.bottom - Self::VISIBLE_SLIVER;
    let position_x = match self {
      HideCorner::BottomLeft => {
        working_area.left + Self::VISIBLE_SLIVER - frame.width()
      }
      HideCorner::BottomRight => working_area.right - Self::VISIBLE_SLIVER,
    };

    Rect::from_xy(position_x, position_y, frame.width(), frame.height())
  }
}

#[cfg(test)]
mod tests {
  use wm_platform::Rect;

  use super::HideCorner;

  #[test]
  fn hides_frame_in_corner_with_sliver_visible() {
    let working_area = Rect::from_ltrb(0, 0, 1920, 1040);
    let frame = Rect::from_xy(300, 200, 800, 600);

    assert_eq!(
      HideCorner::BottomLeft.hidden_frame(&working_area, &frame),
      Rect::from_xy(-799, 1039, 800, 600)
    );
    assert_eq!(
      HideCorner::BottomRight.hidden_frame(&working_area, &frame),
      Rect::from_xy(1919, 1039, 800, 600)
    );
  }
}
