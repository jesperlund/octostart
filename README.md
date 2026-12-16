# Octostart

A fast, keyboard-first Start menu replacement for Windows 11, built with
[GPUI](https://crates.io/crates/gpui) (Zed's UI framework). Inspired by KDE
Plasma's Kickoff and Omarchy. See [DESIGN.md](DESIGN.md) for the design decisions.

> **Status: spike + real app index.** The Win key takeover and the translucent
> GPUI panel from the first spike, now listing your real apps: everything in
> Start's "All apps" (Start Menu shortcuts and Store apps) with their icons,
> fuzzy matching, and ranking by how often and how recently you launch things.

## Try the spike

1. Download `octostart-windows-x64` from the latest
   [CI run](../../actions/workflows/ci.yml), or build it yourself (see below).
2. Run `octostart.exe`. A blue tile icon appears in the notification area, and nothing else shows.
3. Tap the **Win** key. The panel opens above the taskbar on the monitor under the cursor.

| Key | Action |
|---|---|
| type | fuzzy search across apps and Settings pages (`vsc` finds Visual Studio Code, `cmd` finds Command Prompt, `refresh rate` finds Advanced display) |
| ↑ / ↓, PgUp / PgDn, Home / End | move selection |
| Enter | launch |
| Tab / Shift+Tab | next / previous category |
| Ctrl+Backspace | delete the previous word |
| Esc | clear the query, then close |
| F2 | cycle the backdrop: Acrylic → Mica → Mica Alt → Solid (spike only) |

**Apps:** indexed in the background at startup (names first, then icons) and
rescanned when the panel opens if the last scan is over a minute old.
Categories are guessed from app names. Favorites shows your most-launched apps,
topped up with common defaults until Start pins can be imported. Launch history
is kept in `%LOCALAPPDATA%\octostart\history.json`; deleting it resets the ranking.

**Settings pages:** about 110 pages of the Windows Settings app are searchable,
each shown with its place in Settings, e.g. *Advanced display — Settings › System
› Display*. They're found by name, by path (`system display adv`) and by common
words for them (`refresh rate`, `wallpaper`, `dark mode`, `bluetooth`). Enter
opens the page directly via its `ms-settings:` link. They're listed under their
own **Settings** category and kept out of *All apps*.

**Motion:** the footer shows the time from the key press to the panel being on
screen ("shown in X ms"). The content then fades and rises in as one layer.
Slide offsets are snapped to whole device pixels so text and backgrounds move
together, and DWM's own show/hide transitions are turned off. Closing fades the
content out, draws one empty frame and only then hides the window, so nothing
lingers and the next open never flashes old content. Turning off Windows'
*Settings → Accessibility → Visual effects → Animation effects* disables the animations.

**Backdrops:** Acrylic uses the accent-policy API, which works on popup windows.
Mica and Mica Alt use the DWM system backdrop, which didn't render on this
window type in the first spike. It's now re-applied on every show, but that
hasn't been verified on Windows yet.

**Tray menu:** *Open launcher*, *Replace Start menu (Win key)*, *Quit*. Unticking
the middle item gives you the native Start menu back without quitting.

### What to check on real hardware

- [ ] A bare Win tap opens Octostart, and the native Start menu does **not** open.
- [ ] Win+E, Win+R, Win+Shift+S, Win+arrows and the other Win shortcuts still work.
- [ ] Tapping Win again, pressing Esc or clicking outside closes the panel.
- [ ] The panel takes keyboard focus straight away, so you can type without clicking.
- [ ] Acrylic, Mica and Mica Alt (F2) show the desktop through the panel.
- [ ] The opening latency in the footer stays low (the target is under 16 ms).
- [ ] Opening and closing look smooth, and no empty glass lingers after closing.
- [ ] All your apps are listed with icons, including Store apps (Calculator, Terminal).
- [ ] Launching from Octostart opens the app in the foreground.
- [ ] Settings pages (try `advanced display`, `wallpaper`, `bluetooth`) open the right page.
- [ ] Apps you launch often rise to the top of Favorites and of search results.
- [ ] Placement follows the taskbar's alignment (Settings → Personalization →
      Taskbar → Taskbar behaviors) and works on a second monitor with a different scale.

### Known spike limitations

- While an **elevated** (admin) window has focus, Windows doesn't deliver keys to
  the hook, so the native Start menu opens. Fixing this needs a signed `uiAccess`
  build or running elevated, which is a decision for later.
- Clicking the taskbar's Start button still opens the native Start menu.
- Sleep, Restart and Shut down are placeholders. Lock works.

## Building

Rust is pinned in `rust-toolchain.toml`. GPUI is pinned to an exact version in `Cargo.toml`.

```sh
# On Windows (needs the Windows SDK for fxc.exe, which Visual Studio Build Tools installs)
cargo build --release

# On Linux: runs as a normal, always-visible window for UI work, listing
# .desktop apps (or a demo list of Windows apps with OCTOSTART_DEMO_APPS=1)
cargo run

# Unit tests (the search, ranking and categories live in crates/octostart-core)
cargo test

# Type-check the Windows code from Linux, using stub shaders (the binary can't be run)
GPUI_SHADERS_DIR=/path/to/dir/with/empty/*.cso cargo check --target x86_64-pc-windows-msvc
```

Logs go to the console in debug builds. Set `RUST_LOG=octostart=debug` for more detail.
Set `OCTOSTART_SLOWMO=10` to play every animation ten times slower while tuning motion.
