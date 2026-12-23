use std::cell::Cell;

use windows::Win32::{
  Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
  UI::{
    Input::KeyboardAndMouse::{
      GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
      KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LCONTROL,
      VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
      VK_RWIN,
    },
    WindowsAndMessaging::{
      CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK,
      KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
    },
  },
};

use crate::{Dispatcher, Key, KeyCode};

/// Marker value stored in `dwExtraInfo` to identify keyboard input that
/// this application injected itself (e.g. disguise keys). The keyboard
/// hook uses this to ignore its own synthetic events and avoid recursion.
const SELF_INJECTED_MARKER: usize = 0x474C_5A00; // "GLZ\0".

/// Builds a keyboard `INPUT` for the given virtual key, marked as
/// self-injected.
fn key_input(key: VIRTUAL_KEY, is_keyup: bool) -> INPUT {
  INPUT {
    r#type: INPUT_KEYBOARD,
    Anonymous: INPUT_0 {
      ki: KEYBDINPUT {
        wVk: key,
        wScan: 0,
        dwFlags: if is_keyup {
          KEYEVENTF_KEYUP
        } else {
          KEYBD_EVENT_FLAGS(0)
        },
        time: 0,
        dwExtraInfo: SELF_INJECTED_MARKER,
      },
    },
  }
}

/// Disguises a modifier key release to suppress the Windows Start menu,
/// then re-injects the release.
///
/// The Start menu opens when the `Win` key is pressed and released without
/// any intervening key. To suppress this, the caller swallows the real
/// `Win` release and calls this function, which injects a disguise key
/// (`Ctrl`) followed by a synthetic release of the modifier. Because a key
/// is seen between the `Win` press and release, Windows does not open the
/// Start menu. Re-injecting the release ensures the modifier does not
/// remain stuck down.
///
/// `key` is the modifier key to release (e.g. `Key::Win`).
///
/// Returns whether the events were successfully injected. If `false`, the
/// caller must *not* swallow the real release (otherwise the key would be
/// stuck down).
///
/// # Platform-specific
///
/// - **Windows**: Injects `Ctrl` (down + up) then the modifier release.
/// - **macOS**: No-op (returns `false`).
#[must_use]
pub fn disguise_modifier_release(key: Key) -> bool {
  // Resolve the exact virtual key to release. Using the originally pressed
  // key preserves the correct side (e.g. left vs right `Win`).
  let Ok(key_code) = KeyCode::try_from(key) else {
    return false;
  };

  let inputs = [
    // Disguise key. A lone `Ctrl` tap is inert in applications but counts
    // as an intervening key, suppressing the Start menu.
    key_input(VK_LCONTROL, false),
    key_input(VK_LCONTROL, true),
    // Re-injected release of the original modifier key.
    key_input(VIRTUAL_KEY(key_code.0), true),
  ];

  send_inputs(&inputs)
}

/// Injects a disguise key (`Ctrl` down + up) to mark an in-progress
/// modifier hold as "used", so its later release won't open a system menu
/// (e.g. the Start menu).
///
/// Must be called while the modifier is still held. Injection is blocked
/// by UIPI while an elevated window is in the foreground, so callers
/// should inject as early as possible (i.e. before changing focus).
///
/// Returns whether the events were successfully injected.
///
/// # Platform-specific
///
/// - **Windows**: Injects `Ctrl` (down + up).
/// - **macOS**: No-op (returns `false`).
#[must_use]
pub fn inject_disguise_key() -> bool {
  send_inputs(&[
    key_input(VK_LCONTROL, false),
    key_input(VK_LCONTROL, true),
  ])
}

/// Injects the given inputs via `SendInput`.
///
/// Returns whether all inputs were successfully injected.
fn send_inputs(inputs: &[INPUT]) -> bool {
  // SAFETY: `inputs` is a valid, correctly-sized slice of `INPUT`
  // structures that outlives the call.
  let sent = unsafe {
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    SendInput(inputs, std::mem::size_of::<INPUT>() as i32)
  };

  sent as usize == inputs.len()
}

/// Callback stored in [`HOOK`] for intercepting keyboard events.
type HookCallback = Box<dyn Fn(KeyEvent) -> bool>;

thread_local! {
  /// Stores the hook callback for the current thread.
  ///
  /// The hook callback is called for every keyboard event and returns
  /// `true` if the event should be intercepted.
  static HOOK: Cell<Option<HookCallback>> = Cell::default();
}

/// A key event received from the keyboard hook.
#[derive(Clone, Debug)]
pub struct KeyEvent {
  /// The key that was pressed or released.
  pub key: Key,

  /// Key code that generated this event.
  #[allow(dead_code)]
  pub key_code: KeyCode,

  /// Whether the event is for a key press or release.
  pub is_keypress: bool,

  /// Whether the event was injected by this application (identified via a
  /// marker in `dwExtraInfo`). Used to ignore our own synthetic events.
  pub is_injected: bool,
}

impl KeyEvent {
  /// Gets whether the specified key is currently pressed.
  #[allow(clippy::unused_self)]
  pub fn is_key_down(&self, key: Key) -> bool {
    match key {
      Key::Cmd | Key::Win => {
        Self::is_key_down_raw(VK_LWIN.0)
          || Self::is_key_down_raw(VK_RWIN.0)
      }
      Key::Alt => {
        Self::is_key_down_raw(VK_LMENU.0)
          || Self::is_key_down_raw(VK_RMENU.0)
      }
      Key::Ctrl => {
        Self::is_key_down_raw(VK_LCONTROL.0)
          || Self::is_key_down_raw(VK_RCONTROL.0)
      }
      Key::Shift => {
        Self::is_key_down_raw(VK_LSHIFT.0)
          || Self::is_key_down_raw(VK_RSHIFT.0)
      }
      _ => {
        if let Ok(key_code) = KeyCode::try_from(key) {
          Self::is_key_down_raw(key_code.0)
        } else {
          false
        }
      }
    }
  }

  /// Gets whether the specified key is currently down using the raw key
  /// code.
  fn is_key_down_raw(key: u16) -> bool {
    unsafe { (GetKeyState(key.into()) & 0x80) == 0x80 }
  }
}

/// A system-wide low-level keyboard hook.
#[derive(Debug)]
pub struct KeyboardHook {
  handle: HHOOK,
  dispatcher: Dispatcher,
}

impl KeyboardHook {
  /// Creates an instance of `KeyboardHook`.
  ///
  /// The callback is called for every keyboard event and returns `true` if
  /// the event should be intercepted.
  ///
  /// # Panics
  ///
  /// Panics when attempting to register multiple hooks on the dispatcher's
  /// thread.
  pub fn new<F>(
    callback: F,
    dispatcher: &Dispatcher,
  ) -> crate::Result<Self>
  where
    F: Fn(KeyEvent) -> bool + Send + Sync + 'static,
  {
    let handle = dispatcher.dispatch_sync(move || {
      HOOK.with(|state| {
        assert!(
          state.take().is_none(),
          "Only one keyboard hook can be registered on the dispatcher's thread."
        );

        state.set(Some(Box::new(callback)));
      });

      unsafe {
        SetWindowsHookExW(
          WH_KEYBOARD_LL,
          Some(Self::hook_proc),
          HINSTANCE::default(),
          0,
        )
      }
    })??;

    Ok(Self {
      handle,
      dispatcher: dispatcher.clone(),
    })
  }

  /// Terminates the keyboard hook by unregistering it.
  pub fn terminate(&mut self) -> crate::Result<()> {
    unsafe { UnhookWindowsHookEx(self.handle) }?;

    // Dispatch cleanup to the event loop thread since the callback
    // is stored in a thread-local on that thread.
    let _ = self.dispatcher.dispatch_async(|| {
      HOOK.with(|state| {
        state.take();
      });
    });

    Ok(())
  }

  /// Hook procedure for keyboard events.
  ///
  /// For use with `SetWindowsHookExW`.
  extern "system" fn hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> LRESULT {
    // If the code is less than zero, the hook procedure must pass the hook
    // notification directly to other applications.
    if code != 0 {
      return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    // Get struct with the keyboard input event.
    let input = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };

    #[allow(clippy::cast_possible_truncation)]
    let key_code = KeyCode(input.vkCode as u16);
    #[allow(clippy::cast_possible_truncation)]
    let is_keypress =
      wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;

    let is_injected = input.dwExtraInfo == SELF_INJECTED_MARKER;

    let Ok(key) = Key::try_from(key_code) else {
      return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    };

    let key_event = KeyEvent {
      key,
      key_code,
      is_keypress,
      is_injected,
    };

    let should_intercept = HOOK.with(|state| {
      if let Some(callback) = state.take() {
        let result = callback(key_event);
        state.set(Some(callback));
        result
      } else {
        false
      }
    });

    if should_intercept {
      return LRESULT(1);
    }

    unsafe { CallNextHookEx(None, code, wparam, lparam) }
  }
}

impl Drop for KeyboardHook {
  fn drop(&mut self) {
    let _ = self.terminate();
  }
}
