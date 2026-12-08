use std::str::FromStr;

use anyhow::bail;
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::TilingDirection;

/// How the tiling children of a direction container (workspace or split
/// container) are arranged.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TilingLayout {
  /// Children are placed side by side along the tiling direction.
  #[default]
  Tiles,
  /// Children overlap and fill the container. The most recently focused
  /// child is shown on top, with its siblings peeking out by the
  /// accordion padding along the tiling direction.
  Accordion,
}

impl TilingLayout {
  /// Gets the other layout.
  ///
  /// Example:
  /// ```
  /// # use wm_common::TilingLayout;
  /// let layout = TilingLayout::Tiles.inverse();
  /// assert_eq!(layout, TilingLayout::Accordion);
  /// ```
  #[must_use]
  pub fn inverse(&self) -> Self {
    match self {
      Self::Tiles => Self::Accordion,
      Self::Accordion => Self::Tiles,
    }
  }
}

impl FromStr for TilingLayout {
  type Err = anyhow::Error;

  /// Parses a string into a tiling layout.
  ///
  /// Example:
  /// ```
  /// # use wm_common::TilingLayout;
  /// # use std::str::FromStr;
  /// let layout = TilingLayout::from_str("accordion");
  /// assert_eq!(layout.unwrap(), TilingLayout::Accordion);
  /// ```
  fn from_str(unparsed: &str) -> anyhow::Result<Self> {
    match unparsed {
      "tiles" => Ok(Self::Tiles),
      "accordion" => Ok(Self::Accordion),
      _ => bail!("Not a valid tiling layout: {}", unparsed),
    }
  }
}

/// Argument of the `set-tiling-layout` command.
///
/// Each argument describes a layout, a tiling direction, or both.
#[derive(Clone, Debug, PartialEq, Serialize, ValueEnum)]
#[clap(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum TilingLayoutArg {
  Tiles,
  Accordion,
  Horizontal,
  Vertical,
  HTiles,
  VTiles,
  HAccordion,
  VAccordion,
}

impl TilingLayoutArg {
  /// Layout described by the argument, if any.
  #[must_use]
  pub fn layout(&self) -> Option<TilingLayout> {
    match self {
      Self::Tiles | Self::HTiles | Self::VTiles => {
        Some(TilingLayout::Tiles)
      }
      Self::Accordion | Self::HAccordion | Self::VAccordion => {
        Some(TilingLayout::Accordion)
      }
      Self::Horizontal | Self::Vertical => None,
    }
  }

  /// Tiling direction described by the argument, if any.
  #[must_use]
  pub fn direction(&self) -> Option<TilingDirection> {
    match self {
      Self::Horizontal | Self::HTiles | Self::HAccordion => {
        Some(TilingDirection::Horizontal)
      }
      Self::Vertical | Self::VTiles | Self::VAccordion => {
        Some(TilingDirection::Vertical)
      }
      Self::Tiles | Self::Accordion => None,
    }
  }

  /// Whether the argument already describes the given layout and
  /// direction.
  #[must_use]
  pub fn describes(
    &self,
    layout: &TilingLayout,
    direction: &TilingDirection,
  ) -> bool {
    self.layout().is_none_or(|l| l == *layout)
      && self.direction().is_none_or(|d| d == *direction)
  }

  /// Picks the argument to apply, following the `layout` command of
  /// `AeroSpace`: the first argument that does not describe the current
  /// layout and direction. Returns `None` if all arguments already
  /// describe it.
  ///
  /// Example:
  /// ```
  /// # use wm_common::{TilingDirection, TilingLayout, TilingLayoutArg};
  /// let args = [
  ///   TilingLayoutArg::Accordion,
  ///   TilingLayoutArg::Horizontal,
  ///   TilingLayoutArg::Vertical,
  /// ];
  ///
  /// // From tiles, switch to accordion.
  /// let arg = TilingLayoutArg::first_to_apply(
  ///   &args,
  ///   &TilingLayout::Tiles,
  ///   &TilingDirection::Horizontal,
  /// );
  /// assert_eq!(arg, Some(&TilingLayoutArg::Accordion));
  ///
  /// // From a horizontal accordion, switch to vertical.
  /// let arg = TilingLayoutArg::first_to_apply(
  ///   &args,
  ///   &TilingLayout::Accordion,
  ///   &TilingDirection::Horizontal,
  /// );
  /// assert_eq!(arg, Some(&TilingLayoutArg::Vertical));
  /// ```
  #[must_use]
  pub fn first_to_apply<'a>(
    args: &'a [Self],
    layout: &TilingLayout,
    direction: &TilingDirection,
  ) -> Option<&'a Self> {
    args.iter().find(|arg| !arg.describes(layout, direction))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn toggles_accordion_direction() {
    let args = [
      TilingLayoutArg::Accordion,
      TilingLayoutArg::Horizontal,
      TilingLayoutArg::Vertical,
    ];

    let arg = TilingLayoutArg::first_to_apply(
      &args,
      &TilingLayout::Accordion,
      &TilingDirection::Vertical,
    );

    assert_eq!(arg, Some(&TilingLayoutArg::Horizontal));
  }

  #[test]
  fn returns_none_when_all_match() {
    let args = [TilingLayoutArg::HAccordion];

    let arg = TilingLayoutArg::first_to_apply(
      &args,
      &TilingLayout::Accordion,
      &TilingDirection::Horizontal,
    );

    assert_eq!(arg, None);
  }
}
