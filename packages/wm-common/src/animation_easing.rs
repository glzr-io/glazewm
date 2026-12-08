use serde::{Deserialize, Serialize};

/// Easing curve that maps the linear progress of an animation to how far
/// along the animated value is.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AnimationEasing {
  /// Constant speed.
  Linear,

  /// Starts fast and gently slows down.
  EaseOutQuad,

  /// Starts fast and slows down more strongly than `EaseOutQuad`.
  #[default]
  EaseOutCubic,

  /// Speeds up, then slows down.
  EaseInOutCubic,

  /// Overshoots the target slightly before settling, like a spring.
  EaseOutBack,
}

impl AnimationEasing {
  /// Applies the easing curve to `progress`.
  ///
  /// `progress` is clamped to `0.0..=1.0`.
  ///
  /// Returns `0.0` at the start and `1.0` at the end. `EaseOutBack`
  /// exceeds `1.0` in between.
  #[must_use]
  pub fn apply(self, progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);

    match self {
      Self::Linear => t,
      Self::EaseOutQuad => 1.0 - (1.0 - t).powi(2),
      Self::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
      Self::EaseInOutCubic => {
        if t < 0.5 {
          4.0 * t.powi(3)
        } else {
          1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        }
      }
      Self::EaseOutBack => {
        const OVERSHOOT: f32 = 1.701_58;
        1.0
          + (OVERSHOOT + 1.0) * (t - 1.0).powi(3)
          + OVERSHOOT * (t - 1.0).powi(2)
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::AnimationEasing;

  const ALL: [AnimationEasing; 5] = [
    AnimationEasing::Linear,
    AnimationEasing::EaseOutQuad,
    AnimationEasing::EaseOutCubic,
    AnimationEasing::EaseInOutCubic,
    AnimationEasing::EaseOutBack,
  ];

  #[test]
  fn starts_at_zero_and_ends_at_one() {
    for easing in ALL {
      assert!(easing.apply(0.0).abs() < 1e-6, "{easing:?} start");
      assert!((easing.apply(1.0) - 1.0).abs() < 1e-6, "{easing:?} end");
    }
  }

  #[test]
  fn clamps_progress() {
    for easing in ALL {
      assert!((easing.apply(-1.0) - easing.apply(0.0)).abs() < 1e-6);
      assert!((easing.apply(2.0) - easing.apply(1.0)).abs() < 1e-6);
    }
  }

  #[test]
  fn ease_out_curves_lead_linear() {
    for easing in [
      AnimationEasing::EaseOutQuad,
      AnimationEasing::EaseOutCubic,
      AnimationEasing::EaseOutBack,
    ] {
      assert!(easing.apply(0.3) > 0.3, "{easing:?}");
    }
  }

  #[test]
  fn only_ease_out_back_overshoots() {
    let samples = (0..=100u8).map(|step| f32::from(step) / 100.0);

    for easing in ALL {
      let max = samples
        .clone()
        .map(|t| easing.apply(t))
        .fold(f32::MIN, f32::max);

      if easing == AnimationEasing::EaseOutBack {
        assert!(max > 1.05, "{easing:?} should overshoot");
      } else {
        assert!(max <= 1.0 + 1e-6, "{easing:?} should not overshoot");
      }
    }
  }
}
