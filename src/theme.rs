//! Windows light/dark mode and accent colour, read from the registry on every paint so the
//! surfaces follow a theme change without restarting (see DESIGN.md "Colors").

use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD};

/// ARGB colour tokens for one theme (DESIGN.md frontmatter, alpha = round(a * 255)).
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// AccentDark1 in light, AccentLight2 in dark.
    pub accent: u32,
    pub surface: u32,
    pub stroke: u32,
    pub text: u32,
    pub text2: u32,
    pub text_disabled: u32,
    pub hover_tile: u32,
    pub hover_row: u32,
    pub zone: u32,
    pub zone_stroke: u32,
    pub key: u32,
    pub key_stroke: u32,
    pub button: u32,
    pub button_hover: u32,
    pub overlay_stroke: u32,
}

impl Palette {
    pub fn for_mode(dark: bool, accent: u32) -> Self {
        if dark {
            Self {
                accent,
                surface: 0xFF2C2C2C,
                stroke: 0x17FFFFFF,
                text: 0xFFFFFFFF,
                text2: 0xFFC5C5C5,
                text_disabled: 0xFF7A7A7A,
                hover_tile: 0x0FFFFFFF,
                hover_row: 0x0FFFFFFF,
                zone: 0xFF3B3B3B,
                zone_stroke: 0xFF8A8A8A,
                key: 0x0FFFFFFF,
                key_stroke: 0x2EFFFFFF,
                button: 0xFF373737,
                button_hover: 0xFF3D3D3D,
                overlay_stroke: 0x1FFFFFFF,
            }
        } else {
            Self {
                accent,
                surface: 0xFFF9F9F9,
                stroke: 0x14000000,
                text: 0xFF1A1A1A,
                text2: 0xFF5C5C5C,
                text_disabled: 0xFFA0A0A0,
                hover_tile: 0x0A000000,
                hover_row: 0x0D000000,
                zone: 0xFFFFFFFF,
                zone_stroke: 0xFF868686,
                key: 0xFFFFFFFF,
                key_stroke: 0x29000000,
                button: 0xFFFFFFFF,
                button_hover: 0xFFF6F6F6,
                overlay_stroke: 0x1A000000,
            }
        }
    }

    /// The accent fill at 42 % alpha (active drag zone).
    pub fn accent_tint(&self) -> u32 {
        (self.accent & 0x00FF_FFFF) | 0x6B00_0000
    }
}

/// Reads the current Windows app theme and accent.
pub fn current() -> Palette {
    let personalize = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let mut light: u32 = 1;
    let mut size = 4u32;
    let dark = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            personalize,
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut u32 as *mut _),
            Some(&mut size),
        )
        .is_ok()
            && light == 0
    };

    let mut bytes = [0u8; 32];
    let mut size = bytes.len() as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent"),
            w!("AccentPalette"),
            RRF_RT_REG_BINARY,
            None,
            Some(bytes.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .is_ok()
    };
    let accent = ok
        .then(|| accent_from_palette(&bytes[..size as usize], dark))
        .flatten()
        .unwrap_or(if dark { 0xFF4CC2FF } else { 0xFF0067C0 });
    Palette::for_mode(dark, accent)
}

/// AccentPalette is 8 RGBA entries: Light3, Light2, Light1, Base, Dark1, Dark2, Dark3, unused.
fn accent_from_palette(bytes: &[u8], dark: bool) -> Option<u32> {
    let i = if dark { 1 } else { 4 } * 4;
    let e = bytes.get(i..i + 3)?;
    Some(0xFF00_0000 | (e[0] as u32) << 16 | (e[1] as u32) << 8 | e[2] as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_blue_palette_maps_to_fluent_accents() {
        let p: [u8; 32] = [
            0x99, 0xEB, 0xFF, 0, 0x4C, 0xC2, 0xFF, 0, 0x00, 0x91, 0xF8, 0, 0x00, 0x78, 0xD4, 0,
            0x00, 0x67, 0xC0, 0, 0x00, 0x3E, 0x92, 0, 0x00, 0x1A, 0x68, 0, 0xF7, 0x63, 0x0C, 0,
        ];
        assert_eq!(accent_from_palette(&p, false), Some(0xFF0067C0));
        assert_eq!(accent_from_palette(&p, true), Some(0xFF4CC2FF));
        assert_eq!(accent_from_palette(&p[..8], false), None);
    }
}
