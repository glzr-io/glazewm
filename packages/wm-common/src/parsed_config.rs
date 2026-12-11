use serde::{Deserialize, Serialize};
use wm_platform::{
  Color, CornerStyle, Key, Keybinding, LengthUnit, LengthValue,
  OpacityValue, RectDelta,
};

use crate::{app_command::InvokeCommand, AnimationEasing, TilingLayout};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct ParsedConfig {
  pub animations: AnimationsConfig,
  pub binding_modes: Vec<BindingModeConfig>,
  pub gaps: GapsConfig,
  pub general: GeneralConfig,
  pub keybindings: Vec<KeybindingConfig>,
  pub window_behavior: WindowBehaviorConfig,
  pub window_effects: WindowEffectsConfig,
  pub window_rules: Vec<WindowRuleConfig>,
  pub workspaces: Vec<WorkspaceConfig>,
  pub scratchpads: Vec<ScratchpadConfig>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct AnimationsConfig {
  /// Animation of windows sliding to a new position (e.g. when a window
  /// is moved or the tiling layout changes).
  pub window_move: MoveAnimationConfig,

  /// Animation of windows growing into or shrinking out of fullscreen.
  pub fullscreen: MoveAnimationConfig,

  /// Animation of the newly focused window of an accordion.
  pub accordion_focus: AccordionFocusAnimationConfig,

  /// Animation of the windows of a newly displayed workspace sliding in
  /// from the side of the workspace switch. The previous workspace is
  /// still hidden instantly.
  pub workspace_switch: WorkspaceSwitchAnimationConfig,

  /// Animation of the window that gains focus.
  pub window_focus: WindowFocusAnimationConfig,

  /// Animation of a hidden scratchpad window sliding in from the edge
  /// that it's shown at.
  pub scratchpad: MoveAnimationConfig,
}

/// Config of an animation that moves or resizes a window.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct MoveAnimationConfig {
  /// Whether to enable the animation.
  pub enabled: bool,

  /// Duration of the animation in milliseconds.
  pub duration_ms: u32,

  /// Easing curve of the animation.
  pub easing: AnimationEasing,
}

impl Default for MoveAnimationConfig {
  fn default() -> Self {
    MoveAnimationConfig {
      enabled: false,
      duration_ms: 150,
      easing: AnimationEasing::EaseOutCubic,
    }
  }
}

/// Config of the animation of the windows of a newly displayed workspace
/// sliding in.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WorkspaceSwitchAnimationConfig {
  /// Whether to enable the animation.
  pub enabled: bool,

  /// Duration of each window's slide in milliseconds.
  pub duration_ms: u32,

  /// Easing curve of the animation.
  pub easing: AnimationEasing,

  /// Time in milliseconds between the windows of an accordion starting
  /// to slide in, one after another.
  pub accordion_stagger_ms: u32,
}

impl WorkspaceSwitchAnimationConfig {
  /// Gets the config of a single window's slide.
  #[must_use]
  pub fn slide(&self) -> MoveAnimationConfig {
    MoveAnimationConfig {
      enabled: self.enabled,
      duration_ms: self.duration_ms,
      easing: self.easing,
    }
  }
}

impl Default for WorkspaceSwitchAnimationConfig {
  fn default() -> Self {
    WorkspaceSwitchAnimationConfig {
      enabled: false,
      duration_ms: 150,
      easing: AnimationEasing::EaseOutCubic,
      accordion_stagger_ms: 200,
    }
  }
}

/// Config of the animation of the newly focused window of an accordion.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct AccordionFocusAnimationConfig {
  /// Whether to enable the animation.
  pub enabled: bool,

  /// How the newly focused window appears.
  pub style: AccordionFocusStyle,

  /// Duration of the animation in milliseconds.
  pub duration_ms: u32,

  /// Easing curve of the animation.
  pub easing: AnimationEasing,

  /// Opacity that the `fade` style starts from.
  pub fade_from: OpacityValue,
}

impl Default for AccordionFocusAnimationConfig {
  fn default() -> Self {
    AccordionFocusAnimationConfig {
      enabled: false,
      style: AccordionFocusStyle::Fade,
      duration_ms: 150,
      easing: AnimationEasing::EaseOutQuad,
      fade_from: OpacityValue(0.6),
    }
  }
}

/// How the newly focused window of an accordion appears.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccordionFocusStyle {
  /// Fades the window in, without moving it.
  Fade,

  /// Slides the window into place from the side it was peeking out on.
  Slide,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowFocusAnimationConfig {
  /// Whether to enable the animation.
  pub enabled: bool,

  /// Effects to animate. Effects can be combined.
  pub effects: Vec<FocusAnimationEffect>,

  /// Duration of the animation in milliseconds.
  pub duration_ms: u32,

  /// Easing curve of the animation.
  pub easing: AnimationEasing,

  /// Opacity that the `fade` effect starts from.
  pub fade_from: OpacityValue,

  /// Border color that the `glow` effect starts from.
  pub glow_color: Color,
}

impl Default for WindowFocusAnimationConfig {
  fn default() -> Self {
    WindowFocusAnimationConfig {
      enabled: false,
      effects: vec![FocusAnimationEffect::Fade],
      duration_ms: 150,
      easing: AnimationEasing::EaseOutQuad,
      fade_from: OpacityValue(0.6),
      glow_color: Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
      },
    }
  }
}

/// Effect animated on the window that gains focus.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusAnimationEffect {
  /// Fades the window in from `fade_from` opacity.
  ///
  /// Skipped for tiling windows, which were already visible.
  Fade,

  /// Fades the window's border from `glow_color` to its focused color.
  Glow,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct BindingModeConfig {
  /// Name of the binding mode.
  pub name: String,

  /// Display name of the binding mode.
  #[serde(default)]
  pub display_name: Option<String>,

  /// Keybindings that will be active when the binding mode is active.
  #[serde(default)]
  pub keybindings: Vec<KeybindingConfig>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct GapsConfig {
  /// Whether to scale the gaps with the DPI of the monitor.
  pub scale_with_dpi: bool,

  /// Gap between adjacent windows.
  pub inner_gap: LengthValue,

  /// Gap between windows and the screen edge.
  pub outer_gap: RectDelta,

  /// Gap between window and the screen edge if there is only one window
  /// in the workspace
  pub single_window_outer_gap: Option<RectDelta>,

  /// How far windows hidden behind the focused window in an accordion
  /// layout peek out from under it.
  pub accordion_padding: LengthValue,
}

impl Default for GapsConfig {
  fn default() -> Self {
    GapsConfig {
      scale_with_dpi: true,
      inner_gap: LengthValue::from_px(0),
      accordion_padding: LengthValue::from_px(30),
      outer_gap: RectDelta::new(
        LengthValue::from_px(0),
        LengthValue::from_px(0),
        LengthValue::from_px(0),
        LengthValue::from_px(0),
      ),
      single_window_outer_gap: None,
    }
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct GeneralConfig {
  /// Config for automatically moving the cursor.
  pub cursor_jump: CursorJumpConfig,

  /// Whether to automatically focus windows underneath the cursor.
  pub focus_follows_cursor: bool,

  /// Whether to switch back and forth between the previously focused
  /// workspace when focusing the current workspace.
  pub toggle_workspace_on_refocus: bool,

  /// Commands to run when the WM has started (e.g. to run a script or
  /// launch another application).
  pub startup_commands: Vec<InvokeCommand>,

  /// Commands to run just before the WM is shutdown.
  pub shutdown_commands: Vec<InvokeCommand>,

  /// Commands to run after the WM config has reloaded.
  pub config_reload_commands: Vec<InvokeCommand>,

  /// How windows should be hidden when switching workspaces.
  #[serde(deserialize_with = "deserialize_hide_method")]
  pub hide_method: HideMethod,

  /// Affects which windows get shown in the native Windows taskbar.
  pub show_all_in_taskbar: bool,
}

impl Default for GeneralConfig {
  fn default() -> Self {
    GeneralConfig {
      cursor_jump: CursorJumpConfig::default(),
      focus_follows_cursor: false,
      toggle_workspace_on_refocus: true,
      startup_commands: vec![],
      shutdown_commands: vec![],
      config_reload_commands: vec![],
      hide_method: {
        #[cfg(target_os = "macos")]
        {
          HideMethod::PlaceInCorner
        }
        #[cfg(not(target_os = "macos"))]
        {
          HideMethod::Cloak
        }
      },
      show_all_in_taskbar: false,
    }
  }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct CursorJumpConfig {
  /// Whether to automatically move the cursor on the specified trigger.
  pub enabled: bool,

  /// Trigger for cursor jump.
  pub trigger: CursorJumpTrigger,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorJumpTrigger {
  #[default]
  MonitorFocus,
  WindowFocus,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HideMethod {
  Hide,
  #[default]
  Cloak,
  PlaceInCorner,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct KeybindingConfig {
  /// Keyboard shortcut to trigger the keybinding.
  #[serde(
    deserialize_with = "deserialize_bindings",
    serialize_with = "serialize_bindings"
  )]
  pub bindings: Vec<Keybinding>,

  /// WM commands to run when the keybinding is triggered.
  pub commands: Vec<InvokeCommand>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowBehaviorConfig {
  /// New windows are created in this state whenever possible.
  pub initial_state: InitialWindowState,

  /// Sets the default options for when a new window is created. This also
  /// changes the defaults for when the state change commands, like
  /// `set_floating`, are used without any flags.
  pub state_defaults: WindowStateDefaultsConfig,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InitialWindowState {
  #[default]
  Tiling,
  Floating,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowStateDefaultsConfig {
  pub floating: FloatingStateConfig,
  pub fullscreen: FullscreenStateConfig,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct FloatingStateConfig {
  /// Whether to center new floating windows.
  pub centered: bool,

  /// Whether to show floating windows as always on top.
  pub shown_on_top: bool,
}

impl Default for FloatingStateConfig {
  fn default() -> Self {
    FloatingStateConfig {
      centered: true,
      shown_on_top: false,
    }
  }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct FullscreenStateConfig {
  /// Whether to prefer fullscreen windows to be maximized.
  pub maximized: bool,

  /// Whether to show fullscreen windows as always on top.
  pub shown_on_top: bool,
}

impl Default for FullscreenStateConfig {
  fn default() -> Self {
    FullscreenStateConfig {
      maximized: true,
      shown_on_top: false,
    }
  }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowEffectsConfig {
  /// Visual effects to apply to the focused window.
  pub focused_window: WindowEffectConfig,

  /// Visual effects to apply to non-focused windows.
  pub other_windows: WindowEffectConfig,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowEffectConfig {
  /// Config for optionally applying a colored border.
  pub border: BorderEffectConfig,

  /// Config for optionally hiding the title bar.
  pub hide_title_bar: HideTitleBarEffectConfig,

  /// Config for optionally changing the corner style.
  pub corner_style: CornerEffectConfig,

  /// Config for optionally applying transparency.
  pub transparency: TransparencyEffectConfig,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct BorderEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// Color of the window border.
  pub color: Color,
}

impl Default for BorderEffectConfig {
  fn default() -> Self {
    BorderEffectConfig {
      enabled: false,
      color: Color {
        r: 140,
        g: 190,
        b: 255,
        a: 255,
      },
    }
  }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct HideTitleBarEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct CornerEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// Style of the window corners.
  pub style: CornerStyle,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct TransparencyEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// The opacity to apply.
  pub opacity: OpacityValue,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct WindowRuleConfig {
  pub commands: Vec<InvokeCommand>,

  #[serde(rename = "match")]
  pub match_window: Vec<WindowMatchConfig>,

  #[serde(default = "default_window_rule_on")]
  pub on: Vec<WindowRuleEvent>,

  #[serde(default = "default_bool::<true>")]
  pub run_once: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowMatchConfig {
  pub window_process: Option<MatchType>,
  pub window_class: Option<MatchType>,
  pub window_title: Option<MatchType>,
}

/// Due to limitations in `serde_yaml`, we need to use an untagged enum
/// instead of a regular enum for serialization. Using a regular enum
/// causes issues with flow-style objects in YAML.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum MatchType {
  Equals { equals: String },
  Includes { includes: String },
  Regex { regex: String },
  NotEquals { not_equals: String },
  NotRegex { not_regex: String },
}

impl MatchType {
  /// Whether the given value is a match for the match type.
  #[must_use]
  pub fn is_match(&self, value: &str) -> bool {
    match self {
      MatchType::Equals { equals } => value == equals,
      MatchType::Includes { includes } => value.contains(includes),
      MatchType::Regex { regex } => {
        regex::Regex::new(regex).is_ok_and(|re| re.is_match(value))
      }
      MatchType::NotEquals { not_equals } => value != not_equals,
      MatchType::NotRegex { not_regex } => {
        regex::Regex::new(not_regex).is_ok_and(|re| !re.is_match(value))
      }
    }
  }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowRuleEvent {
  /// When a window receives native focus.
  Focus,

  /// When a window is initially managed.
  Manage,

  /// When the title of a window changes.
  TitleChange,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct WorkspaceConfig {
  pub name: String,

  #[serde(default)]
  pub display_name: Option<String>,

  #[serde(default)]
  pub bind_to_monitor: Option<u32>,

  #[serde(default = "default_bool::<false>")]
  pub keep_alive: bool,

  /// Tiling layout the workspace starts with when it is created.
  ///
  /// `None` uses the default layout (`TilingLayout::Tiles`). Only applies
  /// on creation; a live workspace keeps whatever layout it was switched
  /// to, including across config reloads.
  #[serde(default)]
  pub tiling_layout: Option<TilingLayout>,
}

/// Config of a named scratchpad: a window that is hidden until toggled,
/// and then shown floating over the focused workspace.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct ScratchpadConfig {
  /// Unique name, used by `toggle-scratchpad --name <name>`.
  pub name: String,

  /// Windows that can become this scratchpad. Same matchers as window
  /// rules.
  #[serde(default, rename = "match")]
  pub match_window: Vec<WindowMatchConfig>,

  /// Command line to run when the scratchpad is toggled and no matching
  /// window exists. The first matching window that appears afterwards
  /// becomes the scratchpad.
  #[serde(default)]
  pub launch: Option<String>,

  /// Where on the workspace the scratchpad is shown.
  #[serde(default)]
  pub position: ScratchpadPosition,

  /// Width of the scratchpad. Defaults depend on `position`.
  #[serde(default)]
  pub width: Option<LengthValue>,

  /// Height of the scratchpad. Defaults depend on `position`.
  #[serde(default)]
  pub height: Option<LengthValue>,

  /// Space between the scratchpad and the edges of the workspace.
  #[serde(default = "default_scratchpad_margin")]
  pub margin: LengthValue,

  /// Whether to hide the scratchpad when another window gets focus.
  #[serde(default = "default_bool::<false>")]
  pub hide_on_focus_loss: bool,

  /// Whether the scratchpad keeps the size and position the user gives
  /// it (by dragging or with commands) the next time it's shown, instead
  /// of returning to `position`, `width` and `height`.
  #[serde(default = "default_bool::<true>")]
  pub remember_placement: bool,

  /// What a shown scratchpad does when its monitor switches to another
  /// workspace.
  #[serde(default)]
  pub on_workspace_switch: ScratchpadWorkspaceSwitch,
}

/// What a shown scratchpad does when its monitor switches to another
/// workspace.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ScratchpadWorkspaceSwitch {
  /// Stays on the workspace it was shown on.
  #[default]
  Stay,

  /// Moves along to the workspace being switched to, like a sticky
  /// window.
  Follow,
}

/// Where a scratchpad is shown on the workspace.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ScratchpadPosition {
  /// Centered, like a large dialog.
  #[default]
  Center,

  /// Bar along the top edge.
  Top,

  /// Bar along the bottom edge.
  Bottom,

  /// Sidebar along the left edge.
  Left,

  /// Sidebar along the right edge.
  Right,
}

impl ScratchpadPosition {
  /// Gets the default width and height for a scratchpad at this position.
  #[must_use]
  pub fn default_size(self) -> (LengthValue, LengthValue) {
    let percent = |amount: f32| LengthValue {
      amount: amount / 100.0,
      unit: LengthUnit::Percentage,
    };

    match self {
      Self::Center => (percent(70.0), percent(70.0)),
      Self::Top | Self::Bottom => (percent(100.0), percent(40.0)),
      Self::Left | Self::Right => (percent(30.0), percent(100.0)),
    }
  }
}

/// Helper function for the default margin of a scratchpad.
fn default_scratchpad_margin() -> LengthValue {
  LengthValue::from_px(0)
}

/// Helper function for setting a default value for a boolean field.
const fn default_bool<const V: bool>() -> bool {
  V
}

/// Helper function for setting a default value for window rule events.
fn default_window_rule_on() -> Vec<WindowRuleEvent> {
  vec![WindowRuleEvent::Manage, WindowRuleEvent::TitleChange]
}

/// Helper function for serializing a vector of keybindings.
///
/// Returns a vector of strings (e.g. `["cmd+shift+a", "ctrl+shift+b"]`).
fn serialize_bindings<S>(
  bindings: &[Keybinding],
  serializer: S,
) -> Result<S::Ok, S::Error>
where
  S: serde::Serializer,
{
  let binding_strings: Vec<String> = bindings
    .iter()
    .map(|binding| {
      binding
        .keys()
        .iter()
        .map(|key| key.to_string().to_lowercase())
        .collect::<Vec<_>>()
        .join("+")
    })
    .collect();

  binding_strings.serialize(serializer)
}

/// Helper function for deserializing a vector of strings into keybindings.
///
/// Returns a vector of [`Keybinding`].
fn deserialize_bindings<'de, D>(
  deserializer: D,
) -> Result<Vec<Keybinding>, D::Error>
where
  D: serde::de::Deserializer<'de>,
{
  let s: Vec<&str> = serde::de::Deserialize::deserialize(deserializer)?;
  s.iter()
    .map(|keybinding_str| {
      let keys: Vec<Key> = keybinding_str
        .split('+')
        .map(|key| {
          key.trim().parse().or_else(|_| Key::try_from_literal(key))
        })
        .collect::<Result<Vec<Key>, _>>()
        .map_err(serde::de::Error::custom)?;

      Keybinding::new(keys).map_err(serde::de::Error::custom)
    })
    .collect()
}

/// Helper function for deserializing [`HideMethod`].
///
/// On macOS, [`HideMethod::Hide`] and [`HideMethod::Cloak`] are not valid
/// and are automatically converted to [`HideMethod::PlaceInCorner`].
fn deserialize_hide_method<'de, D>(
  deserializer: D,
) -> Result<HideMethod, D::Error>
where
  D: serde::de::Deserializer<'de>,
{
  // LINT: The deserialized value is ignored on macOS, but we still want
  // to produce an error for invalid values.
  #[allow(unused_variables)]
  let method = HideMethod::deserialize(deserializer)?;

  #[cfg(target_os = "macos")]
  {
    Ok(HideMethod::PlaceInCorner)
  }

  #[cfg(not(target_os = "macos"))]
  {
    Ok(method)
  }
}

#[cfg(test)]
mod tests {
  use wm_platform::LengthValue;

  use super::{
    ParsedConfig, ScratchpadPosition, ScratchpadWorkspaceSwitch,
  };
  use crate::AnimationEasing;

  /// Parses a config from YAML.
  fn parse(yaml: &str) -> ParsedConfig {
    serde_yaml::from_str(yaml).expect("config should parse")
  }

  #[test]
  fn sample_config_has_workspace_switch_animation() {
    let config =
      parse(include_str!("../../../resources/assets/sample-config.yaml"));
    let workspace_switch = config.animations.workspace_switch;

    assert!(!workspace_switch.enabled);
    assert_eq!(workspace_switch.duration_ms, 150);
    assert_eq!(workspace_switch.easing, AnimationEasing::EaseOutCubic);
    assert_eq!(workspace_switch.accordion_stagger_ms, 200);
  }

  #[test]
  fn parses_workspace_switch_animation() {
    let config = parse(
      "animations:
  workspace_switch:
    enabled: true
    duration_ms: 300
    easing: 'linear'
    accordion_stagger_ms: 50
",
    );
    let workspace_switch = config.animations.workspace_switch;

    assert!(workspace_switch.enabled);
    assert_eq!(workspace_switch.duration_ms, 300);
    assert_eq!(workspace_switch.easing, AnimationEasing::Linear);
    assert_eq!(workspace_switch.accordion_stagger_ms, 50);
    assert_eq!(workspace_switch.slide().duration_ms, 300);
  }

  #[test]
  fn parses_scratchpads() {
    let config = parse(
      "scratchpads:
  - name: 'terminal'
    match:
      - window_process: { equals: 'WindowsTerminal' }
    launch: 'wt -w new'
    position: 'bottom'
    height: '300px'
    margin: '10px'
    hide_on_focus_loss: true
    remember_placement: false
    on_workspace_switch: 'follow'
  - name: 'notes'
",
    );

    let terminal = &config.scratchpads[0];
    assert_eq!(terminal.name, "terminal");
    assert_eq!(terminal.match_window.len(), 1);
    assert_eq!(terminal.launch.as_deref(), Some("wt -w new"));
    assert_eq!(terminal.position, ScratchpadPosition::Bottom);
    assert_eq!(terminal.width, None);
    assert_eq!(terminal.height, Some(LengthValue::from_px(300)));
    assert_eq!(terminal.margin, LengthValue::from_px(10));
    assert!(terminal.hide_on_focus_loss);
    assert!(!terminal.remember_placement);
    assert_eq!(
      terminal.on_workspace_switch,
      ScratchpadWorkspaceSwitch::Follow
    );

    let notes = &config.scratchpads[1];
    assert_eq!(notes.match_window, Vec::new());
    assert_eq!(notes.launch, None);
    assert_eq!(notes.position, ScratchpadPosition::Center);
    assert_eq!(notes.margin, LengthValue::from_px(0));
    assert!(!notes.hide_on_focus_loss);
    assert!(notes.remember_placement);
    assert_eq!(notes.on_workspace_switch, ScratchpadWorkspaceSwitch::Stay);
  }

  #[test]
  fn rejects_unknown_scratchpad_position() {
    let result = serde_yaml::from_str::<ParsedConfig>(
      "scratchpads:\n  - name: 'a'\n    position: 'middle'\n",
    );

    assert!(result.is_err());
  }

  #[test]
  fn rejects_unknown_scratchpad_workspace_switch() {
    let result = serde_yaml::from_str::<ParsedConfig>(
      "scratchpads:\n  - name: 'a'\n    on_workspace_switch: 'jump'\n",
    );

    assert!(result.is_err());
  }

  #[test]
  fn sample_config_has_no_scratchpads() {
    let config =
      parse(include_str!("../../../resources/assets/sample-config.yaml"));

    assert_eq!(config.scratchpads, Vec::new());
  }

  #[test]
  fn workspace_switch_animation_fills_in_defaults() {
    let config =
      parse("animations:\n  workspace_switch:\n    enabled: true\n");
    let workspace_switch = config.animations.workspace_switch;

    assert!(workspace_switch.enabled);
    assert_eq!(workspace_switch.accordion_stagger_ms, 200);
    assert!(!parse("gaps: {}").animations.workspace_switch.enabled);
  }
}
