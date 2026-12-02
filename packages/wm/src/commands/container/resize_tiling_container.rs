use crate::{
  models::TilingContainer,
  traits::{CommonGetters, TilingSizeGetters, MIN_TILING_SIZE},
};

pub fn resize_tiling_container(
  container_to_resize: &TilingContainer,
  target_size: f32,
) {
  let tiling_siblings =
    container_to_resize.tiling_siblings().collect::<Vec<_>>();

  // Ignore cases where the container is the only child.
  if tiling_siblings.is_empty() {
    container_to_resize.set_tiling_size(1.);
    return;
  }

  // Prevent the container from being smaller than the minimum size, and
  // larger than the space available from sibling containers.
  #[allow(clippy::cast_precision_loss)]
  let clamped_target_size = target_size.clamp(
    MIN_TILING_SIZE,
    1. - (tiling_siblings.len() as f32 * MIN_TILING_SIZE),
  );

  let size_delta = clamped_target_size - container_to_resize.tiling_size();
  container_to_resize.set_tiling_size(clamped_target_size);

  // Get available tiling size amongst siblings.
  let available_size =
    tiling_siblings.iter().fold(0.0, |sum, container| {
      sum + container.tiling_size() - MIN_TILING_SIZE
    });

  // Distribute the available tiling size amongst its siblings.
  for sibling in &tiling_siblings {
    // Get percentage of resize that affects this container. Siblings are
    // resized in proportion to their current size (i.e. larger containers
    // are shrunk more).
    let resize_factor =
      (sibling.tiling_size() - MIN_TILING_SIZE) / available_size;

    let size_delta = resize_factor * size_delta;

    sibling.set_tiling_size(sibling.tiling_size() - size_delta);
  }
}

/// Resizes a container by trading size with one adjacent sibling only.
///
/// Used for edge drags, where only the container on the other side of the
/// dragged edge should give or take space. Other siblings keep their size.
pub fn resize_tiling_container_against(
  container_to_resize: &TilingContainer,
  neighbor: &TilingContainer,
  target_size: f32,
) {
  let combined_size =
    container_to_resize.tiling_size() + neighbor.tiling_size();

  let clamped_target_size = target_size
    .min(combined_size - MIN_TILING_SIZE)
    .max(MIN_TILING_SIZE);

  container_to_resize.set_tiling_size(clamped_target_size);
  neighbor.set_tiling_size(combined_size - clamped_target_size);
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::models::SplitContainer;

  fn split_of(sizes: &[f32]) -> Vec<TilingContainer> {
    let children = sizes
      .iter()
      .map(|_| SplitContainer::mock().call().into())
      .collect::<Vec<TilingContainer>>();
    SplitContainer::mock()
      .tiling_containers(children.clone())
      .call();

    // Attaching rebalances sizes, so they're set afterwards.
    for (child, size) in children.iter().zip(sizes) {
      child.set_tiling_size(*size);
    }

    children
  }

  /// Sizes rounded to hundredths to absorb `f32` error.
  fn sizes(children: &[TilingContainer]) -> Vec<f32> {
    children
      .iter()
      .map(|child| (child.tiling_size() * 100.).round() / 100.)
      .collect()
  }

  #[test]
  fn edge_drag_takes_space_only_from_the_adjacent_sibling() {
    let children = split_of(&[0.25, 0.25, 0.5]);

    resize_tiling_container_against(&children[1], &children[2], 0.5);

    assert_eq!(sizes(&children), vec![0.25, 0.5, 0.25]);
  }

  #[test]
  fn edge_drag_leaves_the_adjacent_sibling_its_minimum_size() {
    let children = split_of(&[0.25, 0.25, 0.5]);

    resize_tiling_container_against(&children[1], &children[0], 0.9);

    assert_eq!(sizes(&children), vec![0.01, 0.49, 0.5]);
  }
}
