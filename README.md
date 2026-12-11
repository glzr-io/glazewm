<div align="center">

> V3 is finally out - check out the changelog [here](https://github.com/glzr-io/GlazeWM/releases) 🔥

  <br>
  <img src="./resources/assets/logo.svg" width="230" alt="GlazeWM logo" />
  <br>

# GlazeWM

**A tiling window manager for Windows inspired by i3wm.**

[![Discord invite][discord-badge]][discord-link]
[![Downloads][downloads-badge]][downloads-link]
[![Good first issues][issues-badge]][issues-link]

GlazeWM lets you easily organize windows and adjust their layout on the fly by using keyboard-driven commands.

[Installation](#installation) •
[Default keybindings](#default-keybindings) •
[Config documentation](#config-documentation) •
[FAQ](#faq) •
[Contributing ↗](https://github.com/glzr-io/glazewm/blob/main/CONTRIBUTING.md)

![Demo video][demo-video]

</div>

### 🌟 Key features

- Simple YAML configuration
- Multi-monitor support
- Customizable rules for specific windows
- Easy one-click installation
- Integration with [Zebar](https://github.com/glzr-io/zebar) as a status bar

## Installation

**The latest version of GlazeWM is downloadable via [releases](https://github.com/glzr-io/GlazeWM/releases).** Zebar can optionally be installed as well via a checkbox during installation.

GlazeWM is also available through several package managers:

**Winget**

```sh
winget install GlazeWM
```

**Chocolatey**

```sh
choco install glazewm
```

**Scoop**

```sh
scoop bucket add extras
scoop install extras/glazewm
```

## Contributing

Help fix something that annoys you, or add a feature you've been wanting for a long time! Contributions are very welcome.

Local development and guidelines are available in the [contributing guide](https://github.com/glzr-io/glazewm/blob/main/CONTRIBUTING.md).

## Default keybindings

On the first launch of GlazeWM, a default configuration can optionally be generated.

Below is a cheat sheet of all available commands and their default keybindings.

![Infographic](/resources/assets/cheatsheet.png)

## Config documentation

The [default config](https://github.com/glzr-io/glazewm/blob/main/resources/assets/sample-config.yaml) file is generated at `%userprofile%\.glzr\glazewm\config.yaml`.

To use a different config file location, you can launch the GlazeWM executable with the CLI argument `--config="..."`, like so:

```sh
./glazewm.exe start --config="C:\<PATH_TO_CONFIG>\config.yaml"
```

Or pass a value for the `GLAZEWM_CONFIG_PATH` environment variable:

```sh
setx GLAZEWM_CONFIG_PATH "C:\<PATH_TO_CONFIG>\config.yaml"
```

With the benefit of using a custom path being that you can choose a different name for the config file, such as `glazewm.yaml`.

The WM and its CLI talk over a local IPC server on port `6123` by default. To run on another port (e.g. to run a second instance for testing), set the `GLAZEWM_IPC_PORT` environment variable for both the WM and the CLI:

```sh
setx GLAZEWM_IPC_PORT 6124
```

An invalid value is ignored with a warning, and the default port is used.

### Config: General

```yaml
general:
  # Commands to run when the WM has started (e.g. to run a script or launch
  # another application).
  startup_commands: []

  # Commands to run just before the WM is shutdown.
  shutdown_commands: []

  # Commands to run after the WM config has reloaded.
  config_reload_commands: []

  # Whether to automatically focus windows underneath the cursor.
  focus_follows_cursor: false

  # Whether to switch back and forth between the previously focused
  # workspace when focusing the current workspace.
  toggle_workspace_on_refocus: false

  cursor_jump:
    # Whether to automatically move the cursor on the specified trigger.
    enabled: true

    # Trigger for cursor jump:
    # - 'monitor_focus': Jump when focus changes between monitors.
    # - 'window_focus': Jump when focus changes between windows.
    trigger: "monitor_focus"
```

### Config: Keybindings

The available keyboard shortcuts can be customized via the `keybindings` option. A keybinding consists of one or more key combinations and one or more commands to run when pressed.

It's recommended to use the alt key for keybindings. The Windows key is unfortunately a pain to remap, since the OS reserves certain keybindings (e.g. `lwin+l`).

```yaml
keybindings:
  # Command(s) to run.
  - commands: ["focus --workspace 1"]

    # Key combination(s) to trigger the keybinding.
    bindings: ["alt+1"]

  # Multiple commands can be run in a sequence (e.g. to move a window to a
  # workspace + focus workspace).
  - commands: ["move --workspace 1", "focus --workspace 1"]
    bindings: ["alt+shift+1"]
```

**Full list of keys that can be used for keybindings:**

<details>
<summary>Keys list</summary>

| Key                   | Description                                                               |
| --------------------- | ------------------------------------------------------------------------- |
| `a` - `z`             | Alphabetical letter keys                                                  |
| `0` - `9`             | Number keys                                                               |
| `numpad0` - `numpad9` | Numerical keypad keys                                                     |
| `f1` - `f24`          | Function keys                                                             |
| `shift`               | Either left or right SHIFT key                                            |
| `lshift`              | The left SHIFT key                                                        |
| `rshift`              | The right SHIFT key                                                       |
| `control`             | Either left or right CTRL key                                             |
| `lctrl`               | The left CTRL key                                                         |
| `rctrl`               | The right CTRL key                                                        |
| `alt`                 | Either left or right ALT key                                              |
| `lalt`                | The left ALT key                                                          |
| `ralt`                | The right ALT key                                                         |
| `lwin`                | The left ⊞ Windows logo key                                               |
| `rwin`                | The right ⊞ Windows logo key                                              |
| `space`               | The spacebar key                                                          |
| `escape`              | The ESCAPE key                                                            |
| `back`                | The BACKSPACE key                                                         |
| `tab`                 | The TAB key                                                               |
| `enter`               | The ENTER key                                                             |
| `left`                | The ← arrow key                                                           |
| `right`               | The → arrow key                                                           |
| `up`                  | The ↑ arrow key                                                           |
| `down`                | The ↓ arrow key                                                           |
| `num_lock`            | The NUM LOCK key                                                          |
| `scroll_lock`         | The SCROLL LOCK key                                                       |
| `caps_lock`           | The CAPS LOCK key                                                         |
| `page_up`             | The PAGE UP key                                                           |
| `page_down`           | The PAGE DOWN key                                                         |
| `insert`              | The INSERT key                                                            |
| `delete`              | The DELETE key                                                            |
| `end`                 | The END key                                                               |
| `home`                | The HOME key                                                              |
| `print_screen`        | The PRINT SCREEN key                                                      |
| `multiply`            | The `*` key (only on numpad)                                              |
| `add`                 | The `+` key (only on numpad)                                              |
| `subtract`            | The `-` key (only on numpad)                                              |
| `decimal`             | The DEL key (only on numpad)                                              |
| `divide`              | The `/` key (only on numpad)                                              |
| `volume_up`           | The volume up key                                                         |
| `volume_down`         | The volume down key                                                       |
| `volume_mute`         | The volume mute key                                                       |
| `media_next_track`    | The media next track key                                                  |
| `media_prev_track`    | The media prev track key                                                  |
| `media_stop`          | The media stop key                                                        |
| `media_play_pause`    | The media play/pause key                                                  |
| `oem_semicolon`       | The `;`/`:` key on a US standard keyboard (varies by keyboard)            |
| `oem_question`        | The `/`/`?` key on a US standard keyboard (varies by keyboard)            |
| `oem_tilde`           | The `` ` ``/`~` key on a US standard keyboard (varies by keyboard)        |
| `oem_open_brackets`   | The `[`/`{` key on a US standard keyboard (varies by keyboard)            |
| `oem_pipe`            | The `\`/`\|` key on a US standard keyboard (varies by keyboard)           |
| `oem_close_brackets`  | The `]`/`}` key on a US standard keyboard (varies by keyboard)            |
| `oem_quotes`          | The `'`/`"` key on a US standard keyboard (varies by keyboard)            |
| `oem_8`               | The `` ` ``/`¬` key on a UK keyboard (varies by keyboard)                 |
| `oem_102`             | The `\`/`\|` key next to left Shift on ISO keyboards (varies by keyboard) |
| `oem_plus`            | The `=`/`+` key on a US standard keyboard (varies by keyboard)            |
| `oem_comma`           | The `,`/`<` key on a US standard keyboard (varies by keyboard)            |
| `oem_minus`           | The `-`/`_` key on a US standard keyboard (varies by keyboard)            |
| `oem_period`          | The `.`/`>` key on a US standard keyboard (varies by keyboard)            |
| `muhenkan`            | The 無変換 (non-convert) key for Japanese keyboard layouts                |
| `henkan`              | The 変換 (convert) key for Japanese keyboard layouts                      |

</details>

If a key is not in the list above, it is likely still supported if you use its character in a keybinding (e.g. `alt+å` for the Norwegian Å character).

> German and US international keyboards treat the right-side alt key differently. For these keyboard layouts, use `ralt+ctrl` instead of `ralt` to bind the right-side alt key.

### Config: Gaps

The gaps between windows can be changed via the `gaps` property in the config file. Inner and outer gaps are set separately.

```yaml
gaps:
  # Gap between adjacent windows.
  inner_gap: "20px"

  # Gap between windows and the screen edge.
  outer_gap:
    top: "20px"
    right: "20px"
    bottom: "20px"
    left: "20px"

  # How far windows hidden behind the focused window in an accordion
  # layout peek out from under it.
  accordion_padding: "30px"
```

### Config: Workspaces

Workspaces need to be predefined via the `workspaces` property in the config file. A workspace is automatically assigned to each monitor on startup.

```yaml
workspaces:
  # This is the unique ID for the workspace. It's used in keybinding
  # commands, and is also the label shown in 3rd-party apps (e.g. Zebar) if
  # `display_name` is not provided.
  - name: "1"

    # Optional override for the workspace label used in 3rd-party apps.
    # Does not need to be unique.
    display_name: "Work"

    # Optionally force the workspace on a specific monitor if it exists.
    # 0 is your leftmost screen, 1 is the next one to the right, and so on.
    bind_to_monitor: 0

    # Optionally prevent workspace from being deactivated when empty.
    keep_alive: false

    # Optional layout the workspace starts with: 'tiles' (default) or
    # 'accordion'. It can still be changed later with `set-tiling-layout`
    # or `toggle-tiling-layout`, and is not reset on config reload.
    tiling_layout: "tiles"
```

### Config: Window rules

Commands can be run when a window is first launched. This is useful for adding window-specific behaviors like always starting a window as fullscreen or assigning to a specific workspace.

Windows can be targeted by their process, class, and title. Multiple matching criteria can be used together to target a window more precisely.

```yaml
window_rules:
  - commands: ["move --workspace 1"]
    match:
      # Move browsers to workspace 1.
      - window_process: { regex: "msedge|brave|chrome" }

  - commands: ["ignore"]
    match:
      # Ignores any Zebar windows.
      - window_process: { equals: "zebar" }

      # Ignores picture-in-picture windows for browsers.
      # Note that *both* the title and class must match for the rule to run.
      - window_title: { regex: "[Pp]icture.in.[Pp]icture" }
        window_class: { regex: "Chrome_WidgetWin_1|MozillaDialogClass" }
```

### Config: Scratchpads

A scratchpad is an app you keep at hand: it stays hidden until you press its key, and then floats over the focused workspace, on any workspace or monitor. Pressing the key again hides it.

The main way to use them is to give each app its own key. Scratchpads are defined via the `scratchpads` option and toggled with `toggle-scratchpad --name <name>`. Each one is shown as a large centered dialog, a bar along the top or bottom edge, or a sidebar along the left or right edge. The default config leaves `alt+oem_tilde` (alt and the `` ` `` key) free for a favorite one.

```yaml
scratchpads:
  - name: "music"
    match:
      - window_process: { equals: "Spotify" }
    # Microsoft Store apps are launched by their app ID (listed by
    # `Get-StartApps` in PowerShell).
    launch: "explorer shell:AppsFolder\\<app ID>"
    position: "right"
    width: "35%"
    hide_on_focus_loss: true

  - name: "terminal"
    # Windows that can become this scratchpad (same as window rules).
    match:
      - window_process: { equals: "WindowsTerminal" }
        window_title: { equals: "scratchpad" }
    # Command to run when no matching window exists yet. The first
    # matching window that appears within 30 seconds becomes the
    # scratchpad.
    launch: "wt -w new --title scratchpad --suppressApplicationTitle"
    # Allowed values: 'center' (default), 'top', 'bottom', 'left', 'right'.
    position: "bottom"
    # Size as a percentage or pixel amount. Defaults depend on the
    # position: 70%x70% for 'center', 100%x40% for 'top' and 'bottom',
    # 30%x100% for 'left' and 'right'.
    height: "40%"
    # Space between the scratchpad and the edges of the workspace.
    margin: "0px"
    # Whether to hide the scratchpad when another window gets focus.
    hide_on_focus_loss: true
    # Whether to keep the placement you give it by dragging or resizing
    # it (or with `move`, `resize`, `position` and `size` commands).
    remember_placement: true
    # What happens when its monitor switches to another workspace while
    # it's shown. Allowed values: 'stay' (default, it stays on its
    # workspace), 'follow' (it moves along to the new workspace).
    on_workspace_switch: "stay"

keybindings:
  - commands: ["toggle-scratchpad --name music"]
    bindings: ["alt+oem_tilde"]
  - commands: ["toggle-scratchpad --name terminal"]
    bindings: ["alt+shift+enter"]
```

`toggle-scratchpad --name <name>`:

- hides the scratchpad if it's focused;
- otherwise (also while one of its dialogs is focused) shows it on the focused workspace (moving it there if it's shown elsewhere) and focuses it;
- if it has no window yet, uses a matching window from the stash (see below) or another open one that matches, or else runs its `launch` command. If no matching window appears within 30 seconds, a warning is logged (check its `match` config).

When a focused scratchpad is hidden, focus goes back to the window that was focused before it was shown, or else to the last focused window on the workspace. When it's hidden because another window got focus (`hide_on_focus_loss`), focus stays on that window.

With `focus_follows_cursor`, a shown scratchpad keeps focus while the cursor moves over other windows, so you can reach for its edges to resize it, and a nudge of the mouse right after it's shown doesn't take focus away (or hide it, with `hide_on_focus_loss`). Click another window, or hide the scratchpad, to move focus away.

With `hide_on_focus_loss`, a scratchpad stays shown while one of its own dialogs (e.g. a file picker) is focused. This is Windows-only; on macOS, most dialogs are sheets attached to the app's window rather than separate windows.

**The stash.** For windows without a key of their own, there's a pocket: `send-to-scratchpad` hides any window in the stash on the fly. The stash keeps its windows in the order they were sent, and one of them is its current window: the one sent, cycled to or hidden last. Stash windows are shown centered at their own size, one at a time.

| Default keys | Command | |
|---|---|---|
| `alt+shift+-` | `send-to-scratchpad` | hides the focused window in the stash; it becomes the current one |
| `alt+-` | `toggle-scratchpad` | shows the current window, and hides it again (hiding doesn't move it to the back, so the same window comes back) |
| `alt+[` / `alt+]` | `cycle-scratchpad --prev` / `--next` | shows the previous or next window instead, which becomes the current one (wrapping around at the ends); when the stash is hidden, it shows the window before or after the current one |
| `alt+shift+[` / `alt+shift+]` | `reorder-scratchpad --prev` / `--next` | moves the current window one place earlier or later in the order |
| `alt+=` / `alt+shift+=` | `resize-scratchpad --grow` / `--shrink` | grows or shrinks the focused scratchpad, named or from the stash (see docking below) |

In the config, these keys are written `oem_minus`, `oem_open_brackets`, `oem_close_brackets` and `oem_plus` (e.g. `alt+shift+oem_minus`, `alt+oem_plus`).

`send-to-scratchpad --name <name>` makes the window that named scratchpad instead.

Window rules don't run for scratchpad windows, so a rule that moves every terminal to a workspace doesn't move a scratchpad terminal away. A window launched for a scratchpad is recognized before window rules run, and again when its title changes (terminals often set their title just after opening).

**Placement.** A scratchpad keeps the placement you give it: drag or resize it, and it's shown there the next time, relative to the workspace's size (so it fits other monitors too), and kept inside the workspace's outer gaps. Dragging and resizing with the mouse and the `move`, `resize`, `position` and `size` commands count; an app resizing itself doesn't, and neither do Windows' own keyboard shortcuts (e.g. Win+Arrow). `reset-scratchpad` puts the focused scratchpad back at its configured placement, and `reset-scratchpad --name <name>` resets a named one, shown or not. Set `remember_placement: false` to always use the configured placement. Remembered placements are forgotten on `wm-reload-config` and when the WM restarts.

**Docking with the keyboard.** `move --direction <left|right|up|down>` on a floating scratchpad (e.g. `alt+shift+h/j/k/l` in the default config) docks it to that edge of its workspace instead of nudging it (so it isn't moved to another monitor this way). From an edge, the opposite direction takes it to the center (not back to wherever it was before it was docked), and any other direction docks it to that edge. A scratchpad shown at its configured edge counts as docked there until you move it. At the center, it has its configured size if it's configured there, or the default center size, or the size you last gave it there with `resize-scratchpad`; it stays centered when resized. At its configured position, a scratchpad has its configured size; at other edges, the default size for that edge. Its `margin` always applies. The dock is remembered while it's hidden and fits any monitor; dragging or resizing it undocks it, and `reset-scratchpad` undoes it.

**Resizing with the keyboard.** `resize-scratchpad --grow` and `resize-scratchpad --shrink` (`alt+oem_plus` and `alt+shift+oem_plus` in the default config) resize the focused scratchpad by a step: 5% of the workspace's width or height by default, or `--step <length>` (larger than zero, e.g. `--step 10%` or `--step 40px`). How it resizes depends on where it is:

- centered (at its configured center position, or taken off an edge with the keyboard) or placed freely by you: width and height change, around its center (a free one is kept inside the workspace minus its `margin`);
- docked to, or configured at, the left or right edge: only the width changes, and it stays against its edge;
- docked to, or configured at, the top or bottom edge: only the height changes, and it stays against its edge.

It never gets larger than the workspace minus its `margin`, nor smaller than 10% of the workspace or 100 px (scaled with the DPI when `scale_with_dpi` is on), whichever is larger. It resizes from its real size: if the app won't get any smaller (e.g. a terminal with a minimum width), shrinking it again puts it back against its edge at the size the app keeps instead of shrinking further. Resizing doesn't undock it. At an edge (or its configured position), the new size belongs to that position: it's used whenever the scratchpad is there again, after hiding it, on other monitors (as a share of the workspace) and when you dock it back there after trying another edge; other edges keep their own size (configured or default). A freely placed scratchpad keeps the new size as part of its placement. Like other remembered placements, the sizes are forgotten by `reset-scratchpad` and `wm-reload-config`, and with `remember_placement: false` they only last until the scratchpad is hidden.

**Workspace switches.** By default, a shown scratchpad stays on its workspace when you switch away, like any floating window, and is hidden along with it. With `on_workspace_switch: 'follow'`, it moves along to the workspace its monitor switches to and keeps its placement. Switching workspace moves focus away from it, so a scratchpad that also has `hide_on_focus_loss` is hidden instead.

**Turning it back into a normal window.** A scratchpad window stops being one, and stays where it is, when:

- it's closed;
- it's made tiling (e.g. with `toggle-tiling`);
- you move it to another workspace (e.g. with `move --workspace 2`).

A scratchpad that's maximized or made fullscreen (e.g. with `toggle-fullscreen`, or a browser via F11) stays a scratchpad: `toggle-scratchpad` still hides it, and it goes back to floating when it's restored.

Moves the WM does itself (showing the scratchpad on the focused workspace, or following a workspace switch) don't count. A named scratchpad that's removed from the config is shown and becomes a normal window on `wm-reload-config`.

A window that became a normal window this way is no longer kept on top of other windows (unless it's sticky), and it stays where you put it: `toggle-scratchpad --name <name>` doesn't take it back, but runs the `launch` command for a new window. `send-to-scratchpad` makes it a scratchpad again.

While hidden, a scratchpad window isn't part of any workspace, so it doesn't keep an otherwise empty workspace alive and IPC queries don't list it. It's still managed, though: when the WM exits (or crashes), hidden scratchpad windows are made visible again. Which windows are scratchpads is kept only while the WM runs: after a restart, `toggle-scratchpad --name <name>` adopts an open matching window again.

In the taskbar, a hidden scratchpad window is treated like a window on a hidden workspace: it stays listed only with `show_all_in_taskbar` (under `general`) on and the default `hide_method: 'cloak'`.

### Sticky windows

A sticky window stays on screen when you switch workspaces: when its monitor switches to another workspace, it moves along, without taking focus from the windows there (on an empty workspace, it's the only window, so it's focused). It's kept on top of other windows, so the windows of the workspaces it follows to don't cover it. This suits windows you keep an eye on, like a video call, a timer, a music player or a chat. (Ignored windows, such as browser picture-in-picture windows in the default config, already stay on screen, since the WM doesn't manage them.)

- `set-sticky` makes the focused window sticky (a tiling window is made floating first, and a fullscreen or minimized one goes back to floating, on top, when it's restored);
- `unset-sticky` makes it a normal floating window again, kept on top only if it was before it was made sticky (or, if it wasn't floating then, if floating windows are by default; a scratchpad stays on top);
- `toggle-sticky` (`alt+y` in the default config) switches between the two.

Only floating windows follow workspace switches. A sticky window that's made fullscreen or minimized stays sticky and follows again once it's floating; one that's made tiling, or that you move to another workspace yourself, is no longer sticky. A sticky scratchpad follows workspace switches whatever its `on_workspace_switch`, unless it has `hide_on_focus_loss`: then it's hidden on a switch. A sticky window is on the workspace its monitor displays, so `move-workspace` takes it along to the other monitor. While it's sticky, it stays on top even after `set-floating --shown-on-top false`. Keeping it on top is Windows-only for now, like `shown_on_top`. IPC queries report it with `isSticky: true`.

Window rules can make windows sticky as they open:

```yaml
window_rules:
  # E.g. keep Teams meeting windows on screen.
  - commands: ["set-sticky"]
    match:
      - window_process: { equals: "ms-teams" }
        window_title: { regex: "Meeting" }

keybindings:
  - commands: ["toggle-sticky"]
    bindings: ["alt+y"]
```

### Config: Window effects

Visual effects can be applied to windows via the `window_effects` option. Currently, colored borders are the only effect available with more to come in the future.

> Note: Window effects are exclusive to Windows 11.

```yaml
window_effects:
  # Visual effects to apply to the focused window.
  focused_window:
    # Highlight the window with a colored border.
    border:
      enabled: true
      color: "#0000ff"

  # Visual effects to apply to non-focused windows.
  other_windows:
    border:
      enabled: false
      color: "#d3d3d3"
```

### Config: Animations

Window animations are opt-in via the `animations` option. All are off by default, and each one is switched on or off on its own with its own duration and easing. Pick the ones you like: moves can slide, windows can grow into fullscreen, accordions and workspaces can slide on switch, scratchpads can slide in, and the window that gains focus can fade in, have its border glow, or both. Changes apply on `wm-reload-config`.

> Note: Animations are exclusive to Windows. The `glow` effect needs Windows 11.

```yaml
animations:
  # Slide windows to their new position (e.g. when moving a window).
  window_move:
    enabled: true
    duration_ms: 150
    # Allowed values: 'linear', 'ease_out_quad', 'ease_out_cubic',
    # 'ease_in_out_cubic', 'ease_out_back' (overshoots like a spring).
    easing: "ease_out_cubic"

  # Grow or shrink windows when entering or leaving fullscreen.
  fullscreen:
    enabled: true
    duration_ms: 150
    easing: "ease_out_cubic"

  # Animate the newly focused window of an accordion. Within an accordion,
  # this replaces the `window_focus` fade (its glow still applies).
  accordion_focus:
    enabled: true
    # Allowed values: 'fade' (fades in without moving), 'slide' (slides
    # into place from the side it was peeking out on).
    style: "fade"
    duration_ms: 150
    easing: "ease_out_quad"
    # Opacity that 'fade' starts from.
    fade_from: "60%"

  # Slide in the windows of a workspace when switching to it, from the
  # side of the switch. The focused window of an accordion slides in
  # first, and the rest follow outward from it one after another, each
  # from its own side. The previous workspace still hides instantly.
  # Not supported with `hide_method: 'place_in_corner'`.
  workspace_switch:
    enabled: false
    duration_ms: 150
    easing: "ease_out_cubic"
    # Time between the windows of an accordion starting to slide in.
    accordion_stagger_ms: 200

  # Animate the window that gains focus.
  window_focus:
    enabled: true
    # Allowed values: 'fade', 'glow'. Effects can be combined. 'fade'
    # only applies to floating and fullscreen windows: tiled windows
    # are already visible (see `accordion_focus` for accordions).
    effects: ["fade"]
    duration_ms: 150
    easing: "ease_out_quad"
    # Opacity that 'fade' starts from.
    fade_from: "60%"
    # Border color that 'glow' starts from. It fades to the focused
    # window's border color.
    glow_color: "#ffffff"

  # Slide in a hidden scratchpad window from the edge it's shown at (from
  # above for centered ones). Not supported with
  # `hide_method: 'place_in_corner'`.
  scratchpad:
    enabled: true
    duration_ms: 150
    easing: "ease_out_cubic"
```

### Config: Window behavior

The `window_behavior` config option exists to customize the states that a window can be in (`tiling`, `floating`, `minimized`, and `fullscreen`).

```yaml
window_behavior:
  # New windows are created in this state whenever possible.
  # Allowed values: 'tiling', 'floating'.
  initial_state: "tiling"

  # Sets the default options for when a new window is created. This also
  # changes the defaults for when the state change commands, like
  # `set-floating`, are used without any flags.
  state_defaults:
    floating:
      # Whether to center floating windows by default.
      centered: true

      # Whether to show floating windows as always on top.
      shown_on_top: false

    fullscreen:
      # Maximize the window if possible. If the window doesn't have a
      # maximize button, then it'll be made fullscreen normally instead.
      maximized: false
```

### Config: Binding modes

Binding modes are used to modify keybindings while GlazeWM is running.

A binding mode can be enabled with `wm-enable-binding-mode --name <NAME>` and disabled with `wm-disable-binding-mode --name <NAME>`.

```yaml
binding_modes:
  # When enabled, the focused window can be resized via arrow keys or HJKL.
  - name: "resize"
    keybindings:
      - commands: ["resize --width -2%"]
        bindings: ["h", "left"]
      - commands: ["resize --width +2%"]
        bindings: ["l", "right"]
      - commands: ["resize --height +2%"]
        bindings: ["k", "up"]
      - commands: ["resize --height -2%"]
        bindings: ["j", "down"]
      # Press enter/escape to return to default keybindings.
      - commands: ["wm-disable-binding-mode --name resize"]
        bindings: ["escape", "enter"]
```

## FAQ

**Q: How do I run GlazeWM on startup?**

Right-click the GlazeWM icon in the system tray and select "Run on system startup".

**Q: How can I create `<insert layout>`?**

You can create custom layouts by changing the tiling direction with `alt+v`. This changes where the next window is placed _in relation to the current window_. If the current window's direction is horizontal, the new window will be placed to the right of it. If it is vertical, it will be placed below it. This also applies when moving windows; the tiling direction of the stationary window will affect where the moved window will be placed.

Community-made scripts like [Dutch-Raptor/GAT-GWM](https://github.com/Dutch-Raptor/GAT-GWM) and [burgr033/GlazeWM-autotiling-python](https://github.com/burgr033/GlazeWM-autotiling-python) can be used to automatically change the tiling direction. Native support for automatic layouts isn't _currently_ supported.

**Q: How do I create a rule for `<insert application>`?**

To match a specific application, you need a command to execute and either the window's process name, title, or class name. For example, if you use Flow-Launcher and want to make the settings window float, you can do the following:

```yaml
window_rules:
  - commands: ["set-floating"]
    match:
      - window_process: { equals: "Flow.Launcher" }
        window_title: { equals: "Settings" }
```

Programs like Winlister or AutoHotkey's Window Spy can be useful for getting info about a window.

**Q: How can I ignore GlazeWM's keybindings when `<insert application>` is focused?**

This isn't currently supported, however, the keybinding `alt+shift+p` in the default config is used to disable all other keybindings until `alt+shift+p` is pressed again.

[discord-badge]: https://img.shields.io/discord/1041662798196908052.svg?logo=discord&colorB=7289DA
[discord-link]: https://discord.gg/ud6z3qjRvM
[downloads-badge]: https://img.shields.io/github/downloads/glzr-io/glazewm/total?logo=github&logoColor=white
[downloads-link]: https://github.com/glzr-io/glazewm/releases
[issues-badge]: https://img.shields.io/badge/good_first_issues-7057ff
[issues-link]: https://github.com/orgs/glzr-io/projects/4/views/1?sliceBy%5Bvalue%5D=good+first+issue
[demo-video]: resources/assets/demo.webp
