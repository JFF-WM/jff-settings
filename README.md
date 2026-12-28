# jff settings

A GTK4 / libadwaita app that edits jff's `config.kdl`. It lives outside `src/` with its
own workspace, so the compositor gains no GTK dependency and `cargo build --release` at the
repo root is unchanged.

```
cd jff-settings
cargo run --release -p jff-settings
```

Needs the development packages of GTK 4.10 or newer and libadwaita 1.4 or newer.

## How it works

- Edits the one file jff reads: `$JFF_CONFIG`, then `$XDG_CONFIG_HOME/jff/config.kdl`,
  then `~/.config/jff/config.kdl`. If there is none, the first change creates it from jff's
  built-in defaults.
- Comments and formatting of everything it doesn't touch are kept.
- Each change is saved half a second after the last one. The save is checked with
  `jff check-config FILE`; if jff refuses it, the old file is put back and a message says why.
  jff watches the file, so a good save applies at once.
- The first save of a session copies an existing file to `config.kdl.bak`.
- If `jff` is not on `PATH`, the check is skipped.
- Settings that only exist by being written (blur, the workspace wall, the border) are
  switched on and off from their first row, and the rows below are greyed out while they are off.
  That way editing a detail never turns a feature on by accident.

## Pages

| Page                 | Tabs                                  | Settings |
| -------------------- | ------------------------------------- | -------- |
| Displays             | Screen, HDR and Color, Gaming         | the monitor map, mode, scale, rotation, VRR, position; HDR, picture, ICC profile, color management; tearing, late drawing, content type |
| Keyboard and Pointer | Typing, Text Helpers, Mouse and Touch | layouts, options, model, repeat, app hotkeys; accents, emoji picker, spell suggestions, tap-hold; touchpad, mouse, single devices, touchscreens, cursor |
| Appearance           | Theme, Windows, Effects               | dark or light, and the colors of each; gaps, corners, decorations, border; blur, window animations, on-screen display, bell |
| Windows              | Behavior, Tiling and Tabs, App Rules  | workspaces, focus, dragging, freezing, unresponsive windows; containers, tabs, rules, templates; window rules, panels hidden from screen sharing |
| Navigation           | Overview, Switcher and Zoom           | overview, workspace wall, hot corner; window switcher, zoom |
| Shortcuts            |                                       | key bindings, with every action jff knows and its arguments |
| System               | Startup, Capture and Clipboard, Power and Logs | restore apps, `autostart`, `sh-autostart`; screenshots, clipboard; power button, display sleep, restart after a hang, graphics card, logging |

Undo in the header (Ctrl+Z) takes back the last saved change, one step per save. It does nothing
when the file was edited by hand since.

## Display modes

The mode row lists what `wlr-randr` reports for that connector, biggest first, with Automatic (no
`mode` line) on top. jff rounds the refresh rate in the config to whole Hz, so 59.94 and 60.00 are one
entry. Without `wlr-randr`, or for a display that isn't connected, the row is a text entry for
`1920x1080@60`. A mode in the file that the display doesn't offer is kept and marked "not offered".

## Limits

- A window rule with several `match` lines shows the first; the others are kept as they are.
- A key combination can only use letters, digits and `+ _ - .` (symbols by name: `comma`).
- If jff refuses a change, the file goes back, but the value stays in the window and later
  saves fail the same way until you fix it. The message says what jff did not like.

## Adding a setting

Add a `Field` to `crates/jff-settings/src/pages.rs`. Use only keys jff knows: an unknown key
inside a known block is an error for jff.

## Translations

The window follows the language of the session (`LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`), or
`/etc/locale.conf` when none is set. English is the default. Translations are in `po/` and built into
the program. Wrap a new text in `tr("...")`, or `trf!("Delete {name}?", name = x)` when it has values;
labels in `pages.rs` need nothing. `cargo test -p jff-settings` names every text without a translation.
