# Octostart: Design Decisions

A fast, simple replacement for the Windows 11 Start menu, built with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) (Zed's UI framework). It's inspired by KDE Plasma's Kickoff and Omarchy.

## 1. Interaction model

| Topic | Decision |
|---|---|
| Layout | **Kickoff-style panel**: search bar on top, category sidebar on the left, result list on the right, and a footer with user and power |
| Trigger | **Win key tap**, through a low-level keyboard hook (`WH_KEYBOARD_LL`) that suppresses the native Start menu. Win+<other key> chords pass through untouched |
| Process | **Resident daemon** with a tray icon. The window is pre-created and hidden, so showing it means un-hiding and focusing it. Target is under 16 ms from key-up to first frame |
| Dismiss | Hides on blur, Esc, or launch. The query is cleared on the next open |
| Keyboard | Standard keys: typing goes straight to search; arrows, Tab (sidebar ↔ list), Enter, Esc |
| Position | **Configurable** anchor and offset. Default follows the taskbar alignment (bottom-center or bottom-left) on the monitor that has the cursor |

```
┌───────────────────────────┐
│ 🔍 Search…                │
├────────┬──────────────────┤
│ ★ Favs │ Firefox          │
│ All    │ Terminal         │
│ Dev    │ VS Code          │
│ Office │ …                │
├────────┴──────────────────┤
│ 👤 user        🔒 ⏾ ⟳ ⏻   │
└───────────────────────────┘
```

## 2. Content and search (v1)

- **Installed apps**: `.lnk` files from the per-user and all-users Start Menu folders, plus UWP/Store apps (via `shell:AppsFolder` / `IShellItem` enumeration). Icons are extracted once and cached on disk.
- **Files and folders**: the **Everything SDK** (voidtools IPC) when Everything is running. Otherwise only recent files are shown, and the UI hints that installing Everything enables full search.
- **System actions**: lock, sleep, restart, shut down, sign out, and `ms-settings:` pages.
- **Ranking**: fuzzy matching (`nucleo-matcher`) combined with **frecency** (a launch count with time decay, stored in `%LOCALAPPDATA%\octostart\history.json`).
- **Categories**: **auto-categorized** by heuristics (a known-apps table, publisher, exe name, Start Menu folder) and **overridable** in the config.
- **Favorites**: the Favs view is the default when the query is empty. It's seeded on first run by **importing the Windows 11 Start pins**, then managed in the config.

## 3. Look and feel

- **Native Mica/Acrylic** backdrop through DWM (`DwmSetWindowAttribute` with `DWMWA_SYSTEMBACKDROP_TYPE`), using GPUI's transparent or blurred window background.
- **Theming**: both of the following.
  - TOML palette files (Tokyo Night, Catppuccin, Gruvbox, Nord and so on) in the Omarchy style.
  - A built-in `system` theme that follows Windows light/dark mode and the accent color.
- **Footer**: the user's avatar and display name (clicking it opens Account settings), and power buttons. Restart and shut down ask for confirmation.

## 4. Configuration

- A single file, `%APPDATA%\octostart\config.toml`, that **hot-reloads** on save. v1 has no settings UI.
- Sketch:

```toml
theme = "system"            # or "tokyo-night", or a path to a .toml file

[window]
anchor = "taskbar"          # taskbar | bottom-left | bottom-center | center
offset = [0, 12]
width = 640
height = 560

[favorites]
apps = ["Firefox", "Windows Terminal", "Visual Studio Code"]

[[category]]
name = "Dev"
match = ["*Code*", "Windows Terminal", "Git*"]

[search]
everything = true
```

## 5. Project and distribution

- A Rust Cargo workspace. GPUI is pinned to an exact crates.io release (`gpui`/`gpui_platform` `=0.3.0`, published from Zed). That's simpler and as reproducible as a git revision.
- Proposed crates:
  - `octostart`: the binary, containing the UI, tray and hotkey code.
  - `octostart-core`: providers (apps, files, system), ranking and config. It has no GUI dependencies, so it can be unit-tested on any OS.
- CI: GitHub Actions `windows-latest` builds the code, runs the tests, and produces a **portable .exe plus an MSI** (WiX via `cargo-wix`), with a winget manifest later. The installer registers autostart.

## 6. Known risks and open items

1. **Win key interception.** A low-level hook has to distinguish a bare Win tap from Win+X chords. It must send a dummy key (e.g. `VK_E8`) to stop the native Start menu from opening, and it must not stall the hook, or Windows silently removes it after the timeout. The hook runs on a dedicated thread.
2. **Mica with GPUI.** GPUI 0.3 supports `MicaBackdrop` itself and clears to transparent for any non-opaque background. The spike sets Mica through GPUI and then overrides `DWMWA_SYSTEMBACKDROP_TYPE` to get Acrylic (`DWMSBT_TRANSIENTWINDOW`), which is what the native Start menu uses. This still needs checking on real hardware.
3. **Importing Windows 11 Start pins.** The pins live in an undocumented binary file (`start2.bin`). The import is best-effort: if parsing fails, fall back to a default favorites list.
4. **UWP enumeration and icons.** Use the `windows` crate (`IShellItem`/`IShellItemImageFactory`) to get high-DPI icons.
5. **Everything SDK.** It's optional at runtime, so load `Everything64.dll` dynamically.

## 7. Milestones

1. **Spike**: a GPUI window with a Mica backdrop, shown and hidden by the Win key hook, from a tray daemon.
2. **Core**: app indexing (lnk + UWP), fuzzy search with frecency, and launching. *Done:* the index enumerates `shell:AppsFolder` (the same list as Start's "All apps") on an STA thread, icons come from `IShellItemImageFactory`, and launching goes through `ShellExecuteEx("shell:AppsFolder\<id>")`. Search, ranking and categories are in the GUI-free `octostart-core` crate.
3. **Kickoff UI**: sidebar categories, favorites, footer, keyboard navigation.
4. **Providers**: Everything file search and system actions.
5. **Polish**: themes, config hot-reload, positioning, Start pin import.
6. **Ship**: MSI installer, autostart, CI releases.
