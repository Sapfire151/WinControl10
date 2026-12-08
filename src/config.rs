use crate::layout::{builtin_layouts, Layout};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_gap")]
    pub gap_px: i32,
    #[serde(default = "default_margin")]
    pub outer_margin_px: i32,
    #[serde(default = "default_true")]
    pub drag_snap_enabled: bool,
    #[serde(default = "default_true")]
    pub drag_snap_require_shift: bool,
    #[serde(default = "default_drag_layout_id")]
    pub drag_snap_layout_id: String,
    #[serde(default = "default_true")]
    pub snap_assist_enabled: bool,
    /// Show Snap Layouts when the cursor rests on a window's maximize button.
    #[serde(default = "default_true")]
    pub hover_maximize_enabled: bool,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    /// WinControl switched Windows' own snap off; uninstalling switches it back on.
    #[serde(default)]
    pub windows_snap_turned_off: bool,
    #[serde(default = "builtin_layouts")]
    pub layouts: Vec<Layout>,
}

/// 2: the drag layout defaults to "auto".
fn default_version() -> u32 {
    2
}
fn default_gap() -> i32 {
    8
}
fn default_margin() -> i32 {
    8
}
fn default_true() -> bool {
    true
}
/// Picks the drag layout from how many windows are on the monitor (`AppConfig::drag_layout`).
pub const AUTO_DRAG_LAYOUT: &str = "auto";

fn default_drag_layout_id() -> String {
    AUTO_DRAG_LAYOUT.to_string()
}
fn default_hotkey() -> String {
    "Ctrl+Alt+Z".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            gap_px: default_gap(),
            outer_margin_px: default_margin(),
            drag_snap_enabled: true,
            drag_snap_require_shift: true,
            drag_snap_layout_id: default_drag_layout_id(),
            snap_assist_enabled: true,
            hover_maximize_enabled: true,
            hotkey: default_hotkey(),
            windows_snap_turned_off: false,
            layouts: builtin_layouts(),
        }
    }
}

impl AppConfig {
    /// The Shift-drag layout for a monitor showing `window_count` windows (the dragged one included).
    /// Auto: 1-2 windows -> 50/50, 3 -> main + 2 stacked, 4+ -> 2x2 grid.
    pub fn drag_layout(&self, window_count: usize) -> Option<&Layout> {
        let id = if self.drag_snap_layout_id == AUTO_DRAG_LAYOUT {
            match window_count {
                0..=2 => "split-50-50",
                3 => "main-two-right",
                _ => "grid-2x2",
            }
        } else {
            self.drag_snap_layout_id.as_str()
        };
        self.layouts.iter().find(|l| l.id == id).or_else(|| self.layouts.first())
    }
}

pub fn config_file_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("WinControl").join("config.json")
    } else {
        PathBuf::from("config.json")
    }
}

pub fn load_or_create_config(path: &Path) -> AppConfig {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            cfg.layouts.retain(|l| !l.zones.is_empty() && l.zones.iter().all(|z| z.is_valid()));
            if cfg.layouts.is_empty() {
                cfg.layouts = builtin_layouts();
            }
            if cfg.version < 2 {
                cfg.version = 2;
                cfg.drag_snap_layout_id = default_drag_layout_id();
                let _ = save_config(path, &cfg);
            }
            return cfg;
        }
    }
    let cfg = AppConfig::default();
    let _ = save_config(path, &cfg);
    cfg
}

pub fn save_config(path: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, json)
}

/// Parses a human-readable hotkey like `"Ctrl+Alt+Z"` into `(win32_modifiers, vk_code)`.
///
/// Modifier bitflags match Win32 `RegisterHotKey`:
/// `MOD_ALT = 0x1`, `MOD_CONTROL = 0x2`, `MOD_SHIFT = 0x4`, `MOD_WIN = 0x8`.
pub fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;

    let mut mods = 0u32;
    let mut vk: Option<u32> = None;

    for part in spec.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" | "meta" => mods |= MOD_WIN,
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            key if key.len() == 1 => {
                let ch = key.as_bytes()[0].to_ascii_uppercase();
                if ch.is_ascii_alphanumeric() {
                    vk = Some(ch as u32);
                } else {
                    return None;
                }
            }
            key if key.starts_with('f') => {
                if let Ok(num) = key[1..].parse::<u32>() {
                    if (1..=24).contains(&num) {
                        vk = Some(0x70 + num - 1);
                    } else {
                        return None;
                    }
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }

    match (mods, vk) {
        (m, Some(code)) if m != 0 => Some((m, code)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hotkey_handles_standard_combos() {
        assert_eq!(parse_hotkey("Ctrl+Alt+Z"), Some((0x2 | 0x1, b'Z' as u32)));
        assert_eq!(
            parse_hotkey("Win + Shift + Space"),
            Some((0x8 | 0x4, 0x20))
        );
        assert_eq!(parse_hotkey("Alt+F4"), Some((0x1, 0x73)));
        assert_eq!(parse_hotkey("Z"), None);
        assert_eq!(parse_hotkey("Ctrl+UnknownKey"), None);
    }

    #[test]
    fn auto_drag_layout_follows_window_count() {
        let mut cfg = AppConfig::default();
        let id = |cfg: &AppConfig, n| cfg.drag_layout(n).unwrap().id.clone();
        assert_eq!(id(&cfg, 1), "split-50-50");
        assert_eq!(id(&cfg, 2), "split-50-50");
        assert_eq!(id(&cfg, 3), "main-two-right");
        assert_eq!(id(&cfg, 7), "grid-2x2");
        cfg.drag_snap_layout_id = "thirds".into();
        assert_eq!(id(&cfg, 2), "thirds");
    }

    #[test]
    fn config_round_trip_in_temp_dir() {
        let dir = std::env::temp_dir().join("wincontrol_test_cfg");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.json");
        let cfg = AppConfig::default();
        save_config(&path, &cfg).expect("save config");
        let loaded = load_or_create_config(&path);
        assert_eq!(loaded.gap_px, cfg.gap_px);
        assert_eq!(loaded.layouts.len(), cfg.layouts.len());
        let _ = fs::remove_dir_all(&dir);
    }
}
