use ambassador::delegatable_trait;
use anyhow::Context;
use uuid::Uuid;
use wm_common::TilingDirection;
use wm_platform::Rect;

use super::{CommonGetters, TilingDirectionGetters};
use crate::models::DirectionContainer;

#[delegatable_trait]
pub trait PositionGetters {
  fn to_rect(&self) -> anyhow::Result<Rect>;
}

/// Gets the rect of a tiling child within a parent that has an accordion
/// layout.
///
/// Every child fills the parent along the inverse of its tiling
/// direction, and overlaps its siblings along the tiling direction. The
/// most recently focused child is inset by `padding` on each side that has
/// siblings, so that its siblings peek out from under it. Follows
/// the accordion layout of `AeroSpace`.
pub fn accordion_child_rect(
  child_id: Uuid,
  parent: &DirectionContainer,
  parent_rect: &Rect,
  padding: i32,
) -> anyhow::Result<Rect> {
  let children = parent
    .tiling_children()
    .map(|child| child.id())
    .collect::<Vec<_>>();

  let index = children
    .iter()
    .position(|id| *id == child_id)
    .context("Child not found in accordion parent.")?;

  // Fall back to the first child if no child has been focused yet.
  let focused_index = parent
    .child_focus_order()
    .find_map(|child| children.iter().position(|id| *id == child.id()))
    .unwrap_or(0);

  let parent_length = match parent.tiling_direction() {
    TilingDirection::Horizontal => parent_rect.width(),
    TilingDirection::Vertical => parent_rect.height(),
  };

  // Keep the focused child at least half the size of the parent.
  let padding = padding.clamp(0, parent_length / 4);

  let (start_padding, end_padding) =
    accordion_paddings(index, focused_index, children.len(), padding);

  let rect = match parent.tiling_direction() {
    TilingDirection::Horizontal => Rect::from_xy(
      parent_rect.x() + start_padding,
      parent_rect.y(),
      parent_rect.width() - start_padding - end_padding,
      parent_rect.height(),
    ),
    TilingDirection::Vertical => Rect::from_xy(
      parent_rect.x(),
      parent_rect.y() + start_padding,
      parent_rect.width(),
      parent_rect.height() - start_padding - end_padding,
    ),
  };

  Ok(rect)
}

/// Gets the padding at the start and end of an accordion child.
///
/// Children before the focused one are shifted towards the start, and
/// children after it towards the end, so that each of them peeks out on
/// its side of the focused child.
fn accordion_paddings(
  index: usize,
  focused_index: usize,
  child_count: usize,
  padding: i32,
) -> (i32, i32) {
  match index {
    _ if child_count <= 1 => (0, 0),
    0 => (0, padding),
    _ if index == child_count - 1 => (padding, 0),
    _ if index + 1 == focused_index => (0, 2 * padding),
    _ if index == focused_index => (padding, padding),
    _ if index == focused_index + 1 => (2 * padding, 0),
    _ => (padding, padding),
  }
}

/// Implements the `PositionGetters` trait for tiling containers that can
/// be resized. This is used by `SplitContainer` and `TilingWindow`.
///
/// Expects that the struct has a wrapping `RefCell` containing a struct
/// with an `id` and a `parent` field.
#[macro_export]
macro_rules! impl_position_getters_as_resizable {
  ($struct_name:ident) => {
    impl PositionGetters for $struct_name {
      fn to_rect(&self) -> anyhow::Result<Rect> {
        let parent = self
          .parent()
          .and_then(|parent| parent.as_direction_container().ok())
          .context("Parent does not have a tiling direction.")?;

        let parent_rect = parent.to_rect()?;

        if parent.tiling_layout() == wm_common::TilingLayout::Accordion {
          let padding =
            self.accordion_padding(&parent.tiling_direction())?;

          return $crate::traits::accordion_child_rect(
            self.id(),
            &parent,
            &parent_rect,
            padding,
          );
        }

        let (horizontal_gap, vertical_gap) = self.inner_gaps()?;
        let inner_gap = match parent.tiling_direction() {
          TilingDirection::Vertical => vertical_gap,
          TilingDirection::Horizontal => horizontal_gap,
        };

        #[allow(
          clippy::cast_precision_loss,
          clippy::cast_possible_truncation,
          clippy::cast_possible_wrap
        )]
        let (width, height) = match parent.tiling_direction() {
          TilingDirection::Vertical => {
            let available_height = parent_rect.height()
              - inner_gap * self.tiling_siblings().count() as i32;

            let height =
              (self.tiling_size() * available_height as f32) as i32;

            (parent_rect.width(), height)
          }
          TilingDirection::Horizontal => {
            let available_width = parent_rect.width()
              - inner_gap * self.tiling_siblings().count() as i32;

            let width =
              (available_width as f32 * self.tiling_size()).round() as i32;

            (width, parent_rect.height())
          }
        };

        let (x, y) = {
          let mut prev_siblings = self
            .prev_siblings()
            .filter_map(|sibling| sibling.as_tiling_container().ok());

          match prev_siblings.next() {
            None => (parent_rect.x(), parent_rect.y()),
            Some(sibling) => {
              let sibling_rect = sibling.to_rect()?;

              match parent.tiling_direction() {
                TilingDirection::Vertical => (
                  parent_rect.x(),
                  sibling_rect.y() + sibling_rect.height() + inner_gap,
                ),
                TilingDirection::Horizontal => (
                  sibling_rect.x() + sibling_rect.width() + inner_gap,
                  parent_rect.y(),
                ),
              }
            }
          }
        };

        Ok(Rect::from_xy(x, y, width, height))
      }
    }
  };
}

#[cfg(test)]
mod tests {
  use wm_common::{TilingDirection, TilingLayout};

  use crate::{
    commands::container::set_focused_descendant,
    models::{Monitor, NonTilingWindow, TilingWindow, Workspace},
    test_utils::{
      MOCK_MONITOR_HEIGHT, MOCK_MONITOR_WIDTH, MOCK_TASKBAR_HEIGHT,
    },
    traits::{PositionGetters, TilingDirectionGetters},
  };

  /// Default `accordion_padding` of `GapsConfig`.
  const PADDING: i32 = 30;

  /// Creates a monitor with a workspace that has three tiling windows in
  /// an accordion layout.
  fn mock_accordion(
    tiling_direction: TilingDirection,
  ) -> (Monitor, Vec<TilingWindow>) {
    let windows = (0..3)
      .map(|_| TilingWindow::mock().call())
      .collect::<Vec<_>>();

    let workspace = Workspace::mock()
      .tiling_direction(tiling_direction)
      .tiling_containers(windows.iter().cloned().map(Into::into).collect())
      .call();

    workspace.set_tiling_layout(TilingLayout::Accordion);

    let monitor = Monitor::mock().workspaces(vec![workspace]).call();

    (monitor, windows)
  }

  /// Gets the (start, length) of each window along the horizontal axis.
  fn horizontal_spans(windows: &[TilingWindow]) -> Vec<(i32, i32)> {
    windows
      .iter()
      .map(|window| {
        let rect = window.to_rect().unwrap();
        (rect.x(), rect.width())
      })
      .collect()
  }

  #[test]
  fn insets_focused_middle_window() {
    let (_monitor, windows) = mock_accordion(TilingDirection::Horizontal);
    set_focused_descendant(&windows[1].clone().into(), None);

    let width = MOCK_MONITOR_WIDTH;

    assert_eq!(
      horizontal_spans(&windows),
      vec![
        (0, width - PADDING),
        (PADDING, width - 2 * PADDING),
        (PADDING, width - PADDING),
      ]
    );
  }

  #[test]
  fn insets_focused_first_window() {
    let (_monitor, windows) = mock_accordion(TilingDirection::Horizontal);
    set_focused_descendant(&windows[0].clone().into(), None);

    let width = MOCK_MONITOR_WIDTH;

    assert_eq!(
      horizontal_spans(&windows),
      vec![
        (0, width - PADDING),
        (2 * PADDING, width - 2 * PADDING),
        (PADDING, width - PADDING),
      ]
    );
  }

  #[test]
  fn positions_children_when_non_tiling_window_was_focused_last() {
    // E.g. after one accordion window is made fullscreen. This used to
    // hang, since `child_focus_order` kept returning the non-tiling
    // window.
    let windows = (0..2)
      .map(|_| TilingWindow::mock().call())
      .collect::<Vec<_>>();
    let fullscreen_window = NonTilingWindow::mock().call();

    let workspace = Workspace::mock()
      .tiling_containers(windows.iter().cloned().map(Into::into).collect())
      .non_tiling_windows(vec![fullscreen_window.clone()])
      .call();
    workspace.set_tiling_layout(TilingLayout::Accordion);
    let _monitor = Monitor::mock().workspaces(vec![workspace]).call();

    set_focused_descendant(&windows[1].clone().into(), None);
    set_focused_descendant(&fullscreen_window.into(), None);

    // The last focused tiling child is inset.
    assert_eq!(
      horizontal_spans(&windows),
      vec![
        (0, MOCK_MONITOR_WIDTH - PADDING),
        (PADDING, MOCK_MONITOR_WIDTH - PADDING)
      ]
    );
  }

  #[test]
  fn fills_parent_across_tiling_direction() {
    let (_monitor, windows) = mock_accordion(TilingDirection::Vertical);
    set_focused_descendant(&windows[2].clone().into(), None);

    let height = MOCK_MONITOR_HEIGHT - MOCK_TASKBAR_HEIGHT;

    for window in &windows {
      let rect = window.to_rect().unwrap();
      assert_eq!((rect.x(), rect.width()), (0, MOCK_MONITOR_WIDTH));
    }

    let focused = windows[2].to_rect().unwrap();
    assert_eq!(
      (focused.y(), focused.height()),
      (PADDING, height - PADDING)
    );
  }
}
