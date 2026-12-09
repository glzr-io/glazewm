use std::{iter, path::PathBuf};

use clap::{error::KindFormatter, Args, Parser, ValueEnum};
use serde::{Deserialize, Deserializer, Serialize};
use tracing::Level;
use uuid::Uuid;
use wm_platform::{
  Delta, Direction, LengthUnit, LengthValue, OpacityValue,
};

use crate::{TilingDirection, TilingLayoutArg};

const VERSION: &str = env!("VERSION_NUMBER");

#[derive(Clone, Debug, Parser)]
#[clap(name = "glazewm", author, version = VERSION, about, long_about = None)]
pub enum AppCommand {
  /// Starts the window manager.
  Start {
    /// Custom path to user config file.
    ///
    /// The default path is `%userprofile%/.glzr/glazewm/config.yaml`
    #[clap(short = 'c', long = "config", value_hint = clap::ValueHint::FilePath)]
    config_path: Option<PathBuf>,

    #[clap(flatten)]
    verbosity: Verbosity,
  },

  /// Retrieves and outputs a specific part of the window manager's state.
  ///
  /// Requires an already running instance of the window manager.
  #[clap(alias = "q")]
  Query {
    #[clap(subcommand)]
    command: QueryCommand,
  },

  /// Invokes a window manager command.
  ///
  /// Requires an already running instance of the window manager.
  #[clap(alias = "c")]
  Command {
    #[clap(long = "id")]
    subject_container_id: Option<Uuid>,

    #[clap(subcommand)]
    command: InvokeCommand,
  },

  /// Subscribes to one or more WM events (e.g. `window_close`), and
  /// continuously outputs the incoming events.
  ///
  /// Requires an already running instance of the window manager.
  Sub {
    /// WM event(s) to subscribe to.
    #[clap(short = 'e', long, value_enum, num_args = 1..)]
    events: Vec<SubscribableEvent>,
  },

  /// Unsubscribes from a prior event subscription.
  ///
  /// Requires an already running instance of the window manager.
  Unsub {
    /// Subscription ID to unsubscribe from.
    #[clap(long = "id")]
    subscription_id: Uuid,
  },
}

impl AppCommand {
  /// Parses `AppCommand` from command line arguments.
  ///
  /// Defaults to `AppCommand::Start` if no arguments are provided.
  #[must_use]
  pub fn parse_with_default(args: &Vec<String>) -> Self {
    if args.len() == 1 {
      AppCommand::Start {
        config_path: None,
        verbosity: Verbosity {
          verbose: false,
          quiet: false,
        },
      }
    } else {
      AppCommand::parse_from(args)
    }
  }
}

/// Verbosity flags to be used with `#[command(flatten)]`.
#[derive(Args, Clone, Debug)]
#[clap(about = None, long_about = None)]
pub struct Verbosity {
  /// Enables verbose logging.
  #[clap(short = 'v', long, action)]
  verbose: bool,

  /// Disables logging.
  #[clap(short = 'q', long, action, conflicts_with = "verbose")]
  quiet: bool,
}

impl Verbosity {
  /// Gets the log level based on the verbosity flags.
  #[must_use]
  pub fn level(&self) -> Level {
    match (self.verbose, self.quiet) {
      (true, _) => Level::DEBUG,
      (_, true) => Level::ERROR,
      _ => Level::INFO,
    }
  }
}

#[derive(Clone, Debug, Parser)]
pub enum QueryCommand {
  /// Outputs metadata about the application (e.g. version number).
  AppMetadata,
  /// Outputs the active binding modes.
  BindingModes,
  /// Outputs the focused container (either a window or an empty
  /// workspace).
  Focused,
  /// Outputs the tiling direction of the focused container.
  TilingDirection,
  /// Outputs all monitors.
  Monitors,
  /// Outputs all windows.
  Windows,
  /// Outputs all active workspaces.
  Workspaces,
  /// Outputs whether the window manager is paused.
  Paused,
}

#[derive(Clone, Debug, PartialEq, ValueEnum)]
#[clap(rename_all = "snake_case")]
pub enum SubscribableEvent {
  All,
  ApplicationExiting,
  BindingModesChanged,
  FocusChanged,
  FocusedContainerMoved,
  MonitorAdded,
  MonitorUpdated,
  MonitorRemoved,
  TilingDirectionChanged,
  TilingLayoutChanged,
  UserConfigChanged,
  WindowManaged,
  WindowUnmanaged,
  WorkspaceActivated,
  WorkspaceDeactivated,
  WorkspaceUpdated,
  PauseChanged,
}

#[derive(Clone, Debug, Parser, PartialEq, Serialize)]
pub enum InvokeCommand {
  AdjustBorders(InvokeAdjustBordersCommand),
  Close,
  Focus(InvokeFocusCommand),
  Ignore,
  Move(InvokeMoveCommand),
  MoveWorkspace {
    #[clap(long)]
    direction: Direction,
  },
  Position(InvokePositionCommand),
  Resize(InvokeResizeCommand),
  UpdateWorkspaceConfig {
    #[clap(long, allow_hyphen_values = true)]
    workspace: Option<String>,
    #[clap(flatten)]
    new_config: InvokeUpdateWorkspaceConfig,
  },
  SetFloating {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    centered: Option<bool>,

    #[clap(long, allow_hyphen_values = true)]
    x_pos: Option<i32>,

    #[clap(long, allow_hyphen_values = true)]
    y_pos: Option<i32>,

    #[clap(long, allow_hyphen_values = true)]
    width: Option<LengthValue>,

    #[clap(long, allow_hyphen_values = true)]
    height: Option<LengthValue>,
  },
  SetFullscreen {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    maximized: Option<bool>,
  },
  SetMinimized,
  SetTiling,
  SetTitleBarVisibility {
    #[clap(required = true, value_enum)]
    visibility: TitleBarVisibility,
  },
  SetTransparency(SetTransparencyCommand),
  ShellExec {
    #[clap(long, action)]
    hide_window: bool,

    #[clap(required = true, trailing_var_arg = true)]
    command: Vec<String>,
  },
  // Reuse `InvokeResizeCommand` struct.
  Size(InvokeResizeCommand),
  ToggleFloating {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    centered: Option<bool>,
  },
  ToggleFullscreen {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    maximized: Option<bool>,
  },
  ToggleMinimized,
  /// Shows or hides a scratchpad.
  ///
  /// With `--name`, toggles the named scratchpad from the config (and
  /// launches it if no window for it exists). Without it, toggles the
  /// current window of the stash (the windows sent with
  /// `send-to-scratchpad`).
  ToggleScratchpad {
    #[clap(long)]
    name: Option<String>,
  },
  /// Hides the window in a scratchpad, to be shown again with
  /// `toggle-scratchpad`.
  ///
  /// With `--name`, the window becomes that named scratchpad (replacing
  /// any window it had). Without it, the window joins the stash, at its
  /// end, and becomes its current window.
  SendToScratchpad {
    #[clap(long)]
    name: Option<String>,
  },
  /// Shows the next or previous window of the stash, which becomes its
  /// current window. The current window it replaces is hidden.
  CycleScratchpad(InvokeScratchpadStep),
  /// Moves the current window of the stash one place towards the next or
  /// previous end of its order.
  ReorderScratchpad(InvokeScratchpadStep),
  /// Puts a scratchpad back at the placement from its config, forgetting
  /// the size and position it was given since.
  ///
  /// With `--name`, resets that named scratchpad. Without it, resets the
  /// focused scratchpad window.
  ResetScratchpad {
    #[clap(long)]
    name: Option<String>,
  },
  /// Grows or shrinks the focused scratchpad by a step. A centered or
  /// freely placed one changes both width and height around its center;
  /// one at the left or right edge changes only its width, and one at
  /// the top or bottom edge only its height, staying against its edge.
  ResizeScratchpad(InvokeResizeScratchpadCommand),
  /// Makes the window sticky: it stays on screen when its monitor
  /// switches to another workspace. Tiling windows are made floating.
  SetSticky,
  /// Makes the window no longer sticky.
  UnsetSticky,
  /// Toggles whether the window is sticky.
  ToggleSticky,
  ToggleTiling,
  ToggleTilingDirection,
  SetTilingDirection {
    #[clap(required = true)]
    tiling_direction: TilingDirection,
  },
  /// Sets the layout and/or tiling direction of the focused container's
  /// parent. With several arguments, applies the first one that doesn't
  /// describe the current state (e.g. `accordion horizontal vertical`
  /// switches to an accordion, then toggles its direction).
  SetTilingLayout {
    #[clap(required = true, num_args = 1.., value_enum)]
    layouts: Vec<TilingLayoutArg>,
  },
  /// Toggles the layout of the focused container's parent between tiles
  /// and accordion.
  ToggleTilingLayout,
  WmCycleFocus {
    #[clap(long, default_value_t = false)]
    omit_floating: bool,

    #[clap(long, default_value_t = false)]
    omit_fullscreen: bool,

    #[clap(long, default_value_t = true)]
    omit_minimized: bool,

    #[clap(long, default_value_t = false)]
    omit_tiling: bool,
  },
  WmDisableBindingMode {
    #[clap(long)]
    name: String,
  },
  WmEnableBindingMode {
    #[clap(long)]
    name: String,
  },
  WmExit,
  WmRedraw,
  WmReloadConfig,
  WmTogglePause,
}

impl<'de> Deserialize<'de> for InvokeCommand {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: Deserializer<'de>,
  {
    // Clap expects an array of string slices where the first argument is
    // the binary name/path. When deserializing commands from the user
    // config, we therefore have to prepend an additional empty argument.
    let unparsed = String::deserialize(deserializer)?;
    let unparsed_split = iter::once("").chain(unparsed.split_whitespace());

    InvokeCommand::try_parse_from(unparsed_split).map_err(|err| {
      // Format the error message and remove the "error: " prefix.
      let err_msg = err.apply::<KindFormatter>().to_string();
      serde::de::Error::custom(err_msg.trim_start_matches("error: "))
    })
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, ValueEnum)]
#[clap(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum TitleBarVisibility {
  Shown,
  Hidden,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokeAdjustBordersCommand {
  #[clap(long, allow_hyphen_values = true)]
  pub top: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub right: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub bottom: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub left: Option<LengthValue>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = false)]
#[allow(clippy::struct_excessive_bools)]
pub struct InvokeFocusCommand {
  #[clap(long)]
  pub direction: Option<Direction>,

  #[clap(long)]
  pub container_id: Option<Uuid>,

  #[clap(long)]
  pub workspace_in_direction: Option<Direction>,

  #[clap(long)]
  pub workspace: Option<String>,

  #[clap(long)]
  pub monitor: Option<usize>,

  #[clap(long)]
  pub next_active_workspace: bool,

  #[clap(long)]
  pub prev_active_workspace: bool,

  #[clap(long)]
  pub next_workspace: bool,

  #[clap(long)]
  pub prev_workspace: bool,

  #[clap(long)]
  pub next_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub prev_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub recent_workspace: bool,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = false)]
#[allow(clippy::struct_excessive_bools)]
pub struct InvokeMoveCommand {
  /// Direction to move the window.
  #[clap(long)]
  pub direction: Option<Direction>,

  /// Move window to workspace in specified direction.
  #[clap(long)]
  pub workspace_in_direction: Option<Direction>,

  /// Name of workspace to move the window.
  #[clap(long)]
  pub workspace: Option<String>,

  #[clap(long)]
  pub next_active_workspace: bool,

  #[clap(long)]
  pub prev_active_workspace: bool,

  #[clap(long)]
  pub next_workspace: bool,

  #[clap(long)]
  pub prev_workspace: bool,

  #[clap(long)]
  pub next_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub prev_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub recent_workspace: bool,
}

impl InvokeMoveCommand {
  /// Whether the command moves the window to a workspace, rather than in
  /// a direction within its workspace.
  #[must_use]
  pub fn moves_to_workspace(&self) -> bool {
    self.workspace_in_direction.is_some()
      || self.workspace.is_some()
      || self.next_active_workspace
      || self.prev_active_workspace
      || self.next_workspace
      || self.prev_workspace
      || self.next_active_workspace_on_monitor
      || self.prev_active_workspace_on_monitor
      || self.recent_workspace
  }
}

/// Which way a stash command steps through the stash's windows.
#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = false)]
pub struct InvokeScratchpadStep {
  /// Towards the window after the current one.
  #[clap(long)]
  pub next: bool,

  /// Towards the window before the current one.
  #[clap(long)]
  pub prev: bool,
}

/// Arguments of `resize-scratchpad`: exactly one of `--grow` and
/// `--shrink`, and optionally the `--step` to resize by.
#[derive(Args, Clone, Debug, PartialEq, Serialize)]
pub struct InvokeResizeScratchpadCommand {
  /// Makes the scratchpad larger.
  #[clap(
    long,
    required_unless_present = "shrink",
    conflicts_with = "shrink"
  )]
  pub grow: bool,

  /// Makes the scratchpad smaller.
  #[clap(long, required_unless_present = "grow")]
  pub shrink: bool,

  /// How much to resize by along each axis that changes, as a percentage
  /// of the workspace's size along that axis or a pixel amount (e.g.
  /// `5%` or `40px`). Must be larger than zero. Defaults to `5%`.
  #[clap(long, value_parser = parse_resize_step)]
  pub step: Option<LengthValue>,
}

/// Parses the `--step` of `resize-scratchpad`: a length larger than zero.
fn parse_resize_step(value: &str) -> Result<LengthValue, String> {
  let step = value
    .parse::<LengthValue>()
    .map_err(|err| err.to_string())?;

  if step.amount > 0.0 {
    Ok(step)
  } else {
    Err(format!("Step must be larger than zero, got '{value}'."))
  }
}

impl InvokeResizeScratchpadCommand {
  /// Gets the step to resize by: the given one, or else 5% of the
  /// workspace's size along each axis.
  #[must_use]
  pub fn step_or_default(&self) -> LengthValue {
    self.step.clone().unwrap_or(LengthValue {
      amount: 0.05,
      unit: LengthUnit::Percentage,
    })
  }
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokeResizeCommand {
  #[clap(long, allow_hyphen_values = true)]
  pub width: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub height: Option<LengthValue>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct SetTransparencyCommand {
  #[clap(long)]
  pub opacity: Option<OpacityValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub opacity_delta: Option<Delta<OpacityValue>>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokePositionCommand {
  #[clap(long, action)]
  pub centered: bool,

  #[clap(long, allow_hyphen_values = true)]
  pub x_pos: Option<i32>,

  #[clap(long, allow_hyphen_values = true)]
  pub y_pos: Option<i32>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokeUpdateWorkspaceConfig {
  #[clap(long, allow_hyphen_values = true)]
  pub name: Option<String>,

  #[clap(long, allow_hyphen_values = true)]
  pub display_name: Option<String>,

  #[clap(long)]
  pub bind_to_monitor: Option<u32>,

  #[clap(long)]
  pub keep_alive: Option<bool>,
}

#[cfg(test)]
mod tests {
  use clap::Parser;
  use wm_platform::LengthValue;

  use super::InvokeCommand;

  /// Parses a command as written in the user config.
  fn parse(command: &str) -> InvokeCommand {
    InvokeCommand::try_parse_from(
      std::iter::once("").chain(command.split_whitespace()),
    )
    .expect("command should parse")
  }

  /// Whether the given `move` command moves the window to a workspace.
  fn moves_to_workspace(command: &str) -> bool {
    match parse(command) {
      InvokeCommand::Move(args) => args.moves_to_workspace(),
      other => panic!("expected a move command, got {other:?}"),
    }
  }

  #[test]
  fn move_in_direction_stays_on_workspace() {
    assert!(!moves_to_workspace("move --direction left"));
  }

  #[test]
  fn move_to_any_workspace_target_moves_to_workspace() {
    for command in [
      "move --workspace-in-direction right",
      "move --workspace 1",
      "move --next-active-workspace",
      "move --prev-active-workspace",
      "move --next-workspace",
      "move --prev-workspace",
      "move --next-active-workspace-on-monitor",
      "move --prev-active-workspace-on-monitor",
      "move --recent-workspace",
    ] {
      assert!(moves_to_workspace(command), "{command}");
    }
  }

  #[test]
  fn parses_reset_scratchpad_command() {
    assert!(matches!(
      parse("reset-scratchpad --name term"),
      InvokeCommand::ResetScratchpad { name: Some(name) } if name == "term"
    ));
    assert!(matches!(
      parse("reset-scratchpad"),
      InvokeCommand::ResetScratchpad { name: None }
    ));
  }

  #[test]
  fn parses_resize_scratchpad_command() {
    match parse("resize-scratchpad --grow") {
      InvokeCommand::ResizeScratchpad(args) => {
        assert!(args.grow && !args.shrink);
        assert_eq!(args.step, None);
        assert_eq!(args.step_or_default(), length("5%"));
      }
      other => panic!("expected resize-scratchpad, got {other:?}"),
    }

    for (command, step) in [
      ("resize-scratchpad --shrink --step 40px", "40px"),
      ("resize-scratchpad --step 10% --shrink", "10%"),
    ] {
      match parse(command) {
        InvokeCommand::ResizeScratchpad(args) => {
          assert!(args.shrink && !args.grow, "{command}");
          assert_eq!(args.step_or_default(), length(step), "{command}");
        }
        other => panic!("expected resize-scratchpad, got {other:?}"),
      }
    }
  }

  #[test]
  fn resize_scratchpad_needs_exactly_one_change_and_valid_step() {
    for command in [
      "resize-scratchpad",
      "resize-scratchpad --step 5%",
      "resize-scratchpad --grow --shrink",
      "resize-scratchpad --grow --step",
      "resize-scratchpad --grow --step big",
      "resize-scratchpad --grow --step 0%",
      "resize-scratchpad --grow --step 0px",
      "resize-scratchpad --shrink --step=-5%",
    ] {
      assert!(
        InvokeCommand::try_parse_from(
          std::iter::once("").chain(command.split_whitespace())
        )
        .is_err(),
        "{command}"
      );
    }
  }

  /// Parses a length such as `5%` or `40px`.
  fn length(value: &str) -> LengthValue {
    value.parse().expect("valid length")
  }

  #[test]
  fn parses_stash_step_commands() {
    for (command, next) in [
      ("cycle-scratchpad --next", true),
      ("cycle-scratchpad --prev", false),
    ] {
      assert!(matches!(
        parse(command),
        InvokeCommand::CycleScratchpad(step) if step.next == next && step.prev != next
      ));
    }

    for (command, next) in [
      ("reorder-scratchpad --next", true),
      ("reorder-scratchpad --prev", false),
    ] {
      assert!(matches!(
        parse(command),
        InvokeCommand::ReorderScratchpad(step) if step.next == next && step.prev != next
      ));
    }
  }

  #[test]
  fn stash_step_needs_exactly_one_direction() {
    for command in [
      "cycle-scratchpad",
      "cycle-scratchpad --next --prev",
      "reorder-scratchpad",
    ] {
      assert!(
        InvokeCommand::try_parse_from(
          std::iter::once("").chain(command.split_whitespace())
        )
        .is_err(),
        "{command}"
      );
    }
  }

  #[test]
  fn parses_sticky_commands() {
    assert!(matches!(parse("set-sticky"), InvokeCommand::SetSticky));
    assert!(matches!(parse("unset-sticky"), InvokeCommand::UnsetSticky));
    assert!(matches!(
      parse("toggle-sticky"),
      InvokeCommand::ToggleSticky
    ));
  }
}
