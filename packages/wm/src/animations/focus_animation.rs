use wm_common::{
  FocusAnimationEffect, WindowEffectsConfig, WindowFocusAnimationConfig,
};
use wm_platform::{
  Color, NativeWindow, NativeWindowWindowsExt, OpacityValue, WS_EX_LAYERED,
};

use super::{interpolate_color, interpolate_f32, AnimationSteps};

/// Border color that the `glow` effect fades towards when the focused
/// window has no border color configured. Close to the default Windows 11
/// window border.
const NEUTRAL_BORDER: Color = Color {
  r: 64,
  g: 64,
  b: 64,
  a: 255,
};

/// Animation of a window gaining focus, along with which window effects
/// it takes over.
pub struct FocusAnimation {
  pub steps: AnimationSteps,

  /// Whether the animation sets the window's final transparency, in which
  /// case the transparency effect shouldn't be applied separately.
  pub animates_transparency: bool,

  /// Whether the animation sets the window's final border color, in which
  /// case the border effect shouldn't be applied separately.
  pub animates_border: bool,
}

/// Builds the focus animation for a window.
///
/// Returns `None` if none of the configured effects apply to the window.
pub fn focus_animation(
  native: &NativeWindow,
  animation_config: &WindowFocusAnimationConfig,
  effects_config: &WindowEffectsConfig,
) -> Option<FocusAnimation> {
  let fade = animation_config
    .effects
    .contains(&FocusAnimationEffect::Fade)
    .then(|| {
      FadeEffect::new(
        animation_config,
        effects_config,
        native.has_window_style_ex(WS_EX_LAYERED),
      )
    })
    .flatten();

  let glow = animation_config
    .effects
    .contains(&FocusAnimationEffect::Glow)
    .then(|| GlowEffect::new(animation_config, effects_config));

  if fade.is_none() && glow.is_none() {
    return None;
  }

  let animates_transparency = fade.is_some();
  let animates_border = glow.is_some();

  let frame_native = native.clone();
  let frame_fade = fade.clone();
  let frame_glow = glow.clone();
  let native = native.clone();

  let steps = AnimationSteps {
    frame: Box::new(move |eased| {
      let fade_res = frame_fade
        .as_ref()
        .map_or(Ok(()), |fade| fade.draw(&frame_native, eased));

      let glow_res = frame_glow
        .as_ref()
        .map_or(Ok(()), |glow| glow.draw(&frame_native, eased));

      // A single effect can fail without the window being gone (e.g.
      // border colors are unsupported on Windows 10), in which case the
      // other effect keeps animating.
      if let Err(err) = fade_res.and(glow_res) {
        if !frame_native.is_valid() {
          return Err(err);
        }

        tracing::trace!("Failed to draw focus animation frame: {err}");
      }

      Ok(())
    }),
    finish: Box::new(move || {
      if let Some(fade) = &fade {
        if let Err(err) = fade.finish(&native) {
          tracing::debug!("Failed to finish fade animation: {err}");
        }
      }

      if let Some(glow) = &glow {
        if let Err(err) = glow.finish(&native) {
          tracing::debug!("Failed to finish glow animation: {err}");
        }
      }
    }),
    // The window's transparency and border are only set by the animation,
    // so it has to finish even when it's interrupted.
    finish_on_cancel: true,
    target: None,
    delay: std::time::Duration::ZERO,
    on_start: None,
  };

  Some(FocusAnimation {
    steps,
    animates_transparency,
    animates_border,
  })
}

/// Fades the window in to its focused opacity.
#[derive(Clone, Debug, PartialEq)]
struct FadeEffect {
  from: f32,
  to: f32,

  /// Whether to remove the window's layered style once faded in, since no
  /// transparency effect is configured.
  clear_when_done: bool,
}

impl FadeEffect {
  /// Creates the effect, or returns `None` if the window shouldn't fade.
  fn new(
    animation_config: &WindowFocusAnimationConfig,
    effects_config: &WindowEffectsConfig,
    is_layered: bool,
  ) -> Option<Self> {
    let focused_transparency = &effects_config.focused_window.transparency;
    let is_transparency_enabled = focused_transparency.enabled
      || effects_config.other_windows.transparency.enabled;

    // A layered window that the transparency effect doesn't manage does
    // its own layering (e.g. per-pixel alpha), which setting its opacity
    // would break.
    if is_layered && !is_transparency_enabled {
      return None;
    }

    let to = if focused_transparency.enabled {
      focused_transparency.opacity.0.clamp(0.0, 1.0)
    } else {
      1.0
    };

    let from = animation_config.fade_from.0.clamp(0.0, 1.0);

    (from < to).then_some(Self {
      from,
      to,
      clear_when_done: !is_transparency_enabled,
    })
  }

  /// Draws the frame for the eased progress.
  fn draw(&self, native: &NativeWindow, eased: f32) -> anyhow::Result<()> {
    let opacity =
      interpolate_f32(self.from, self.to, eased).clamp(self.from, self.to);

    native.set_transparency(&OpacityValue(opacity))?;
    Ok(())
  }

  /// Sets the window's final opacity.
  fn finish(&self, native: &NativeWindow) -> anyhow::Result<()> {
    if self.clear_when_done {
      native.clear_transparency()?;
    } else {
      native.set_transparency(&OpacityValue(self.to))?;
    }

    Ok(())
  }
}

/// Fades the window's border from a glow color to its focused color.
#[derive(Clone, Debug)]
struct GlowEffect {
  from: Color,

  /// Focused border color, or `None` for the system default.
  to: Option<Color>,
}

impl GlowEffect {
  /// Creates the effect.
  fn new(
    animation_config: &WindowFocusAnimationConfig,
    effects_config: &WindowEffectsConfig,
  ) -> Self {
    let border = &effects_config.focused_window.border;

    Self {
      from: animation_config.glow_color.clone(),
      to: border.enabled.then(|| border.color.clone()),
    }
  }

  /// Draws the frame for the eased progress.
  fn draw(&self, native: &NativeWindow, eased: f32) -> anyhow::Result<()> {
    let to = self.to.as_ref().unwrap_or(&NEUTRAL_BORDER);
    let color = interpolate_color(&self.from, to, eased);

    native.set_border_color(Some(&color))?;
    Ok(())
  }

  /// Sets the window's final border color.
  fn finish(&self, native: &NativeWindow) -> anyhow::Result<()> {
    native.set_border_color(self.to.as_ref())?;
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use wm_common::{WindowEffectsConfig, WindowFocusAnimationConfig};
  use wm_platform::OpacityValue;

  use super::FadeEffect;

  fn fade(
    effects: &WindowEffectsConfig,
    is_layered: bool,
  ) -> Option<FadeEffect> {
    FadeEffect::new(
      &WindowFocusAnimationConfig::default(),
      effects,
      is_layered,
    )
  }

  #[test]
  fn fades_to_opaque_and_clears_without_transparency_effect() {
    let effect = fade(&WindowEffectsConfig::default(), false);

    assert_eq!(
      effect,
      Some(FadeEffect {
        from: 0.6,
        to: 1.0,
        clear_when_done: true,
      })
    );
  }

  #[test]
  fn skips_self_layered_windows() {
    assert_eq!(fade(&WindowEffectsConfig::default(), true), None);
  }

  #[test]
  fn fades_to_focused_transparency() {
    let mut effects = WindowEffectsConfig::default();
    effects.focused_window.transparency.enabled = true;
    effects.focused_window.transparency.opacity = OpacityValue(0.9);

    let effect = fade(&effects, true).expect("fade");

    assert!((effect.to - 0.9).abs() < 1e-6);
    assert!(!effect.clear_when_done);
  }

  #[test]
  fn skips_when_already_at_or_below_start_opacity() {
    let mut effects = WindowEffectsConfig::default();
    effects.focused_window.transparency.enabled = true;
    effects.focused_window.transparency.opacity = OpacityValue(0.5);

    assert_eq!(fade(&effects, false), None);
  }
}
