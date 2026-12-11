use serde::{Deserialize, Serialize};
use uuid::Uuid;
use wm_platform::{Rect, RectDelta};

use crate::{ActiveDrag, DisplayState, WindowState};

/// User-friendly representation of a tiling or non-tiling window.
///
/// Used for IPC and debug logging.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowDto {
  pub id: Uuid,
  pub parent_id: Option<Uuid>,
  pub has_focus: bool,
  pub tiling_size: Option<f32>,
  pub width: i32,
  pub height: i32,
  pub x: i32,
  pub y: i32,
  pub state: WindowState,
  pub prev_state: Option<WindowState>,
  pub display_state: DisplayState,
  pub border_delta: RectDelta,
  pub floating_placement: Rect,
  pub handle: isize,
  pub title: String,
  #[cfg(target_os = "windows")]
  pub class_name: String,
  pub process_name: String,
  pub active_drag: Option<ActiveDrag>,

  /// Whether the window stays on screen when its monitor switches to
  /// another workspace. Only floating windows are moved along.
  #[serde(default)]
  pub is_sticky: bool,
}
