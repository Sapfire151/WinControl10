<div align="center">

# WinControl

**Windows 11 Snap Layouts — brought to Windows 10**

[![Rust](https://img.shields.io/badge/built%20with-Rust-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue?logo=windows)](https://www.microsoft.com/windows)
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)

*A lightweight, single-binary, native Win32 window manager that runs silently in your system tray.*

</div>

---

## Features

| Feature | Description |
|---|---|
| **Hover Snap** | Rest the cursor on any window's **maximize button** for ~0.4 s — the Snap Layouts flyout opens instantly. Click a zone, move away to dismiss. |
| **Snap Picker** | `Ctrl+Alt+Z` — Floating Windows 11-style layout chooser with 7 built-in presets and live full-screen previews. |
| **Drag-to-Snap** | Hold `Shift` and drag any window — zone overlays appear on the monitor under the cursor. Drop to snap. |
| **Snap Assist** | After snapping, optionally fill remaining zones from a list of open windows. |
| **Quick Halves** | Instant half-screen shortcuts without opening the picker. |
| **Multi-Monitor** | Full per-monitor DPI awareness and taskbar work-area respect. |
| **System Tray** | Left-click to open layouts; right-click to toggle features, switch layout, undo, or edit config. |

### Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl + Alt + Z` | Open Snap Layouts picker |
| `Ctrl + Alt + ←` | Snap to left 50% |
| `Ctrl + Alt + →` | Snap to right 50% |
| `Ctrl + Alt + U` | Undo last snap |
| `1` – `7` + `Enter` | Select layout preset (while picker is open) |
| `Arrow Keys` | Navigate zones (while picker is open) |

---

## Install (One Command)

Paste this into PowerShell, Command Prompt, or the Win+R box on any Windows 10/11 PC. You don't need to clone the repo or install Rust:

```powershell
powershell -c "irm https://raw.githubusercontent.com/Sapfire151/WinControl10/master/install.ps1 | iex"
```

That's it. The script will:
1. **Download** the latest `WinControl.exe` from [GitHub Releases](https://github.com/Sapfire151/WinControl10/releases) to `%LOCALAPPDATA%\WinControl\`
2. **Register** it to run automatically at Windows startup
3. **Launch** it immediately — look for the tray icon

Updates are automatic: every push to `master` publishes a new release, and the installed app checks hourly and updates itself. You can also run the same command again to update right away.

> From a local clone, `.\install.ps1` builds from source instead (requires [Rust & Cargo](https://rustup.rs/)).

---

## Uninstall (One Command)

```powershell
powershell -c "irm https://raw.githubusercontent.com/Sapfire151/WinControl10/master/uninstall.ps1 | iex"
```

Removes everything:
- Stops any running WinControl process
- Deletes the startup registry entry (`HKCU\...\Run`)
- Removes `%LOCALAPPDATA%\WinControl\` (binary)
- Removes `%APPDATA%\WinControl\` (config & data)

---

## Manual Build & CLI

```powershell
# Build only
cargo build --release

# Run directly from the build output
.\target\release\WinControl.exe

# Register startup without install script
.\target\release\WinControl.exe --install

# Uninstall startup + app data
.\target\release\WinControl.exe --uninstall

# Diagnostics
.\target\release\WinControl.exe --list-monitors
.\target\release\WinControl.exe --list-layouts
.\target\release\WinControl.exe --help
```

---

## Configuration

WinControl auto-creates its config on first run:

```
%APPDATA%\WinControl\config.json
```

> [!TIP]
> Right-click the tray icon → **Open config.json** to edit it live. Changes take effect after **Reload Config** from the tray menu.

| Key | Default | Description |
|---|---|---|
| `gap_px` | `8` | Gap between snapped windows |
| `outer_margin_px` | `8` | Screen-edge margin |
| `hotkey` | `"Ctrl+Alt+Z"` | Snap picker hotkey |
| `drag_snap_enabled` | `true` | Enable drag-to-snap |
| `drag_snap_require_shift` | `true` | Require Shift key to activate drag-snap |
| `hover_maximize_enabled` | `true` | Enable hover-on-maximize-button |
| `snap_assist_enabled` | `true` | Show Snap Assist after snapping |
| `layouts` | *(7 presets)* | Custom zone layout definitions |

### Custom Layouts

Zones use a **normalized `[0.0 … 1.0]` coordinate system** relative to the monitor work area:

```json
{
  "layouts": [
    {
      "id": "my-thirds",
      "name": "Three Equal Columns",
      "description": "Three equal vertical zones",
      "zones": [
        { "x": 0.0, "y": 0.0, "w": 0.333, "h": 1.0 },
        { "x": 0.333, "y": 0.0, "w": 0.334, "h": 1.0 },
        { "x": 0.667, "y": 0.0, "w": 0.333, "h": 1.0 }
      ]
    }
  ]
}
```

---

## Architecture

```
WinControl/
├── src/
│   ├── main.rs        ← Entry point, CLI dispatch, startup registration
│   ├── app.rs         ← Win32 message loop, hotkeys, drag hooks, picker logic
│   ├── config.rs      ← Config loading/saving, hotkey parsing
│   ├── layout.rs      ← Zone definitions, 7 built-in presets, hit testing
│   ├── monitor.rs     ← Multi-monitor enumeration, per-monitor DPI
│   ├── renderer.rs    ← GDI+ layered-window overlay rendering
│   ├── tray.rs        ← System tray icon & context menu
│   └── window_mgr.rs  ← Window filtering, snap calculations, DWM frame compensation
├── install.ps1        ← One-command download (or build) + install + startup + launch
├── uninstall.ps1      ← One-command full removal
└── Cargo.toml
```

> [!NOTE]
> WinControl is a **single-instance** background process (enforced by a named Win32 mutex). DWM invisible border offsets are compensated using `DWMWA_EXTENDED_FRAME_BOUNDS` for pixel-perfect snapping.

---

<div align="center">

Made entirely with Breeze Code · Windows 10 / 11

</div>
