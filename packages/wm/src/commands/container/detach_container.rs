use anyhow::Context;
use wm_common::{TilingDirection, TilingStrategy};

use super::flatten_split_container;
use crate::{
  models::{Container, TilingContainer, WindowContainer},
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters, MIN_TILING_SIZE,
  },
};

/// Remove a child and return its former parent and position, accounting
/// for any splits that would otherwise be left empty.
fn unlink_container(
  child_to_remove: &Container,
) -> anyhow::Result<(Container, usize)> {
  while let Some(split_parent) = child_to_remove
    .parent()
    .and_then(|parent| parent.as_split().cloned())
  {
    if split_parent.child_count() != 1 {
      break;
    }
    flatten_split_container(split_parent)?;
  }

  let parent = child_to_remove.parent().context("No parent.")?;
  let index = child_to_remove.index();

  parent
    .borrow_children_mut()
    .retain(|c| c.id() != child_to_remove.id());

  parent
    .borrow_child_focus_order_mut()
    .retain(|id| *id != child_to_remove.id());

  *child_to_remove.borrow_parent_mut() = None;

  Ok((parent, index))
}

/// Give the closed tile's space to the next tile, or the previous tile
/// if the closed tile was last in its row or column.
pub fn detach_closed_window(
  window: &WindowContainer,
) -> anyhow::Result<()> {
  let (parent, index) = unlink_container(&window.as_container())?;
  if !window.is_tiling_window() {
    return Ok(());
  }

  let tiles = parent.tiling_children().collect::<Vec<_>>();
  let Some(neighbor) = tiles
    .iter()
    .find(|tile| tile.index() >= index)
    .or_else(|| tiles.last())
  else {
    return Ok(());
  };

  if tiles.len() == 1 {
    neighbor.set_tiling_size(1.0);
    return Ok(());
  }

  // Removing a gap increases the pixels available to all tiles. Convert
  // the other tiles' shares to the new span to keep their dividers still.
  let spans = available_spans(&parent, neighbor, tiles.len());
  let mut occupied = 0.0;
  for tile in tiles.iter().filter(|tile| *tile != neighbor) {
    if let Some((before, after)) = spans {
      let old = tile.tiling_size();
      // A densely packed stack can already be below the resize minimum.
      let size = (old * before / after).max(old.min(MIN_TILING_SIZE));
      tile.set_tiling_size(size);
    }
    occupied += tile.tiling_size();
  }
  neighbor.set_tiling_size(1.0 - occupied);
  Ok(())
}

/// Available space along the tiling axis before and after one gap is
/// removed. Without usable geometry, transfer just the removed share.
#[allow(clippy::cast_precision_loss)]
fn available_spans(
  parent: &Container,
  neighbor: &TilingContainer,
  remaining: usize,
) -> Option<(f32, f32)> {
  let (horizontal, vertical) = neighbor.inner_gaps().ok()?;
  let rect = parent.to_rect().ok()?;
  let (span, gap) =
    match parent.as_direction_container().ok()?.tiling_direction() {
      TilingDirection::Horizontal => (rect.width(), horizontal),
      TilingDirection::Vertical => (rect.height(), vertical),
    };
  let before = span as f32 - gap as f32 * remaining as f32;
  let after = before + gap as f32;
  (gap > 0 && before > 0.0).then_some((before, after))
}

/// Detach a container and redistribute space using the requested strategy.
#[allow(clippy::needless_pass_by_value)]
pub fn detach_container(
  child_to_remove: Container,
  tiling_strategy: &TilingStrategy,
) -> anyhow::Result<()> {
  let (parent, _) = unlink_container(&child_to_remove)?;

  // Resize the siblings if it is a tiling container.
  if let Ok(child_to_remove) = child_to_remove.as_tiling_container() {
    let tiling_siblings = parent.tiling_children().collect::<Vec<_>>();

    #[allow(clippy::cast_precision_loss)]
    match tiling_strategy {
      TilingStrategy::MasterStack => {
        let total = tiling_siblings.len() as f32;

        if total == 1.0 {
          tiling_siblings[0].set_tiling_size(1.0);
        } else if total >= 2.0 {
          // Re-apply master-stack sizing: first child keeps 50%,
          // the rest share the other 50% equally.
          let stack_size = 0.5 / (total - 1.0);

          for (i, sibling) in tiling_siblings.iter().enumerate() {
            if i == 0 {
              sibling.set_tiling_size(0.5);
            } else {
              sibling.set_tiling_size(stack_size);
            }
          }
        }
      }
      TilingStrategy::Equal => {
        // TODO: Share logic with `resize_tiling_container`.
        let available_size =
          tiling_siblings.iter().fold(0.0, |sum, container| {
            sum + container.tiling_size() - MIN_TILING_SIZE
          });

        // Adjust size of the siblings based on the freed up space.
        for sibling in &tiling_siblings {
          let resize_factor =
            (sibling.tiling_size() - MIN_TILING_SIZE) / available_size;

          let size_delta = resize_factor * child_to_remove.tiling_size();
          sibling.set_tiling_size(sibling.tiling_size() + size_delta);
        }
      }
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_common::TilingStrategy;

  use super::detach_container;
  use crate::{
    commands::container::attach_container,
    models::{TilingWindow, Workspace},
    traits::{CommonGetters, TilingSizeGetters},
  };

  #[test]
  fn masterstack_detach_returns_to_even_split() {
    let strategy = TilingStrategy::MasterStack;
    let workspace = Workspace::mock().call();

    // Insert window A (100%).
    let a = TilingWindow::mock().call();
    attach_container(
      &a.clone().into(),
      &workspace.clone().into(),
      None,
      &strategy,
    )
    .unwrap();

    // Insert window B (50% | 50%).
    let b = TilingWindow::mock().call();
    attach_container(
      &b.clone().into(),
      &workspace.clone().into(),
      None,
      &strategy,
    )
    .unwrap();

    // Insert window C (50% | 25% | 25%).
    let c = TilingWindow::mock().call();
    attach_container(
      &c.clone().into(),
      &workspace.clone().into(),
      None,
      &strategy,
    )
    .unwrap();

    let sizes: Vec<f32> = workspace
      .tiling_children()
      .map(|child| child.tiling_size())
      .collect();
    assert_eq!(sizes, vec![0.5, 0.25, 0.25], "after inserting 3rd window");

    // Ordinary detach still uses the configured strategy.
    detach_container(c.into(), &strategy).unwrap();

    let sizes: Vec<f32> = workspace
      .tiling_children()
      .map(|child| child.tiling_size())
      .collect();
    assert_eq!(sizes, vec![0.5, 0.5], "after detaching 3rd window");
  }
}
