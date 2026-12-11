//! Opt-in window animations (`animations` in the user config).
//!
//! Animations change native window properties (position, opacity, border
//! color) frame by frame on the tokio runtime. The WM's own state is
//! never animated: it always holds the final values.

#[cfg(target_os = "windows")]
mod focus_animation;
#[cfg(target_os = "windows")]
mod move_animation;
mod scratchpad_reveal;
mod window_animations;
mod workspace_slide;

#[cfg(target_os = "windows")]
pub use focus_animation::*;
#[cfg(target_os = "windows")]
pub use move_animation::*;
pub use scratchpad_reveal::*;
pub use window_animations::*;
// LINT: Only used by the Windows-specific animations.
#[cfg_attr(not(target_os = "windows"), allow(unused_imports))]
use wm_platform::{Color, Rect};
pub use workspace_slide::*;

/// Interpolates between two values. `eased` is `0.0` at `from` and `1.0`
/// at `to`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn interpolate_f32(from: f32, to: f32, eased: f32) -> f32 {
  from + (to - from) * eased
}

/// Interpolates between two integers, rounding to the nearest one.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn interpolate_i32(from: i32, to: i32, eased: f32) -> i32 {
  #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
  let value =
    interpolate_f32(from as f32, to as f32, eased).round() as i32;
  value
}

/// Interpolates between two rects edge by edge.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn interpolate_rect(from: &Rect, to: &Rect, eased: f32) -> Rect {
  Rect::from_ltrb(
    interpolate_i32(from.left, to.left, eased),
    interpolate_i32(from.top, to.top, eased),
    interpolate_i32(from.right, to.right, eased),
    interpolate_i32(from.bottom, to.bottom, eased),
  )
}

/// Interpolates between two colors channel by channel. Channels are
/// clamped to their valid range for easings that overshoot.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn interpolate_color(from: &Color, to: &Color, eased: f32) -> Color {
  let channel = |from: u8, to: u8| {
    let value = interpolate_f32(f32::from(from), f32::from(to), eased)
      .round()
      .clamp(0.0, f32::from(u8::MAX));

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = value as u8;
    value
  };

  Color {
    r: channel(from.r, to.r),
    g: channel(from.g, to.g),
    b: channel(from.b, to.b),
    a: channel(from.a, to.a),
  }
}

#[cfg(test)]
mod tests {
  use wm_common::{
    AccordionFocusStyle, AnimationEasing, FocusAnimationEffect,
    ParsedConfig,
  };
  use wm_platform::{Color, Rect};

  use super::{interpolate_color, interpolate_i32, interpolate_rect};

  #[test]
  fn interpolates_rects() {
    let tile = Rect::from_ltrb(100, 100, 900, 700);
    let screen = Rect::from_ltrb(0, 0, 1920, 1080);

    assert_eq!(interpolate_rect(&tile, &screen, 0.0), tile);
    assert_eq!(interpolate_rect(&tile, &screen, 1.0), screen);
    assert_eq!(
      interpolate_rect(&tile, &screen, 0.5),
      Rect::from_ltrb(50, 50, 1410, 890)
    );
  }

  #[test]
  fn sample_config_has_animations_disabled() {
    let config: ParsedConfig = serde_yaml::from_str(include_str!(
      "../../../../resources/assets/sample-config.yaml"
    ))
    .expect("sample config parses");

    let animations = config.animations;
    assert!(!animations.window_move.enabled);
    assert_eq!(animations.window_move.duration_ms, 150);
    assert!(!animations.fullscreen.enabled);
    assert!(!animations.accordion_focus.enabled);
    assert!(!animations.workspace_switch.enabled);
    assert!(!animations.window_focus.enabled);
    assert!(!animations.scratchpad.enabled);
    assert_eq!(
      animations.window_focus.effects,
      vec![FocusAnimationEffect::Fade]
    );
  }

  #[test]
  fn parses_combined_focus_effects() {
    let config: ParsedConfig = serde_yaml::from_str(
      "animations:
  window_move:
    enabled: true
    easing: 'ease_out_back'
  window_focus:
    enabled: true
    effects: ['fade', 'glow']
    fade_from: '40%'
    glow_color: '#ff0000'
",
    )
    .expect("config parses");

    let animations = config.animations;
    assert!(animations.window_move.enabled);
    assert_eq!(
      animations.window_move.easing,
      AnimationEasing::EaseOutBack
    );
    // Unset fields keep their defaults.
    assert_eq!(animations.window_move.duration_ms, 150);
    assert_eq!(
      animations.window_focus.effects,
      vec![FocusAnimationEffect::Fade, FocusAnimationEffect::Glow]
    );
    assert!((animations.window_focus.fade_from.0 - 0.4).abs() < 1e-6);
    assert_eq!(animations.window_focus.glow_color.r, 255);
    assert_eq!(animations.window_focus.glow_color.g, 0);
  }

  #[test]
  fn move_animations_are_switched_separately() {
    let config: ParsedConfig = serde_yaml::from_str(
      "animations:
  fullscreen:
    enabled: true
    duration_ms: 250
",
    )
    .expect("config parses");

    let animations = config.animations;
    assert!(animations.fullscreen.enabled);
    assert_eq!(animations.fullscreen.duration_ms, 250);
    // Other move animations stay off.
    assert!(!animations.window_move.enabled);
    assert!(!animations.accordion_focus.enabled);
    assert!(!animations.workspace_switch.enabled);
  }

  #[test]
  fn parses_accordion_focus_style() {
    let config: ParsedConfig = serde_yaml::from_str(
      "animations:
  accordion_focus:
    enabled: true
",
    )
    .expect("config parses");
    assert_eq!(
      config.animations.accordion_focus.style,
      AccordionFocusStyle::Fade
    );

    let config: ParsedConfig = serde_yaml::from_str(
      "animations:
  accordion_focus:
    style: 'slide'
",
    )
    .expect("config parses");
    assert_eq!(
      config.animations.accordion_focus.style,
      AccordionFocusStyle::Slide
    );

    assert!(serde_yaml::from_str::<ParsedConfig>(
      "animations:
  accordion_focus:
    style: 'bounce'
",
    )
    .is_err());
  }

  #[test]
  fn rejects_unknown_effect() {
    let result = serde_yaml::from_str::<ParsedConfig>(
      "animations:
  window_focus:
    effects: ['spin']
",
    );

    assert!(result.is_err());
  }

  #[test]
  fn interpolates_integers() {
    assert_eq!(interpolate_i32(100, 200, 0.0), 100);
    assert_eq!(interpolate_i32(100, 200, 0.5), 150);
    assert_eq!(interpolate_i32(200, 100, 0.25), 175);
    assert_eq!(interpolate_i32(-50, 50, 1.0), 50);
    // Overshooting easings go past the target.
    assert_eq!(interpolate_i32(0, 100, 1.1), 110);
  }

  #[test]
  fn interpolates_and_clamps_colors() {
    let black = Color {
      r: 0,
      g: 0,
      b: 0,
      a: 255,
    };
    let white = Color {
      r: 255,
      g: 255,
      b: 255,
      a: 255,
    };

    let mid = interpolate_color(&black, &white, 0.5);
    assert_eq!((mid.r, mid.g, mid.b, mid.a), (128, 128, 128, 255));

    let overshot = interpolate_color(&black, &white, 1.2);
    assert_eq!((overshot.r, overshot.g, overshot.b), (255, 255, 255));
  }
}
