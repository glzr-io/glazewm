use wm_platform::Direction;

use crate::models::Workspace;

pub enum WorkspaceTarget {
  Name(String),
  /// A specific workspace instance. Unlike `Name`, this is unambiguous
  /// when `per_monitor_workspaces` is enabled and multiple monitors have
  /// a workspace with the same name.
  Workspace(Workspace),
  Recent,
  NextActive,
  PreviousActive,
  NextActiveInMonitor,
  PreviousActiveInMonitor,
  Next,
  Previous,
  #[allow(dead_code)]
  Direction(Direction),
}
