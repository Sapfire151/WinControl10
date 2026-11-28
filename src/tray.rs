use crate::config::AppConfig;
use std::mem::size_of;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HGDIOBJ};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_APP, WM_LBUTTONUP, WM_RBUTTONUP,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
pub const IDM_OPEN_PICKER: usize = 1001;
pub const IDM_UNDO_SNAP: usize = 1002;
pub const IDM_TOGGLE_DRAG: usize = 1003;
pub const IDM_TOGGLE_ASSIST: usize = 1004;
pub const IDM_OPEN_CONFIG: usize = 1005;
pub const IDM_RELOAD_CONFIG: usize = 1006;
pub const IDM_EXIT: usize = 1007;
pub const IDM_TOGGLE_HOVER: usize = 1008;
pub const IDM_LAYOUT_BASE: usize = 2000;

const TRAY_ICON_ID: u32 = 1;

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
}

impl TrayIcon {
    pub fn create(hwnd: HWND) -> Result<Self, String> {
        let hicon = create_snap_tray_icon()?;
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            ..Default::default()
        };
        let tip = "WinControl — Snap Layouts";
        for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                let _ = DestroyIcon(hicon);
                return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
            }
        }
        Ok(Self { hwnd, hicon })
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            let _ = DestroyIcon(self.hicon);
        }
    }
}

/// Programmatically paints a crisp 32x32 ARGB Snap Layouts icon (no external .ico asset needed).
fn create_snap_tray_icon() -> Result<HICON, String> {
    const W: i32 = 32;
    const H: i32 = 32;
    let mut pixels = vec![0u32; (W * H) as usize];

    let fill_rect = |buf: &mut [u32], x0: i32, y0: i32, x1: i32, y1: i32, color: u32| {
        for y in y0.max(0)..y1.min(H) {
            for x in x0.max(0)..x1.min(W) {
                buf[(y * W + x) as usize] = color;
            }
        }
    };

    // Dark rounded-square plate
    fill_rect(&mut pixels, 2, 2, 30, 30, 0xFF181A22);
    // Border
    fill_rect(&mut pixels, 2, 2, 30, 3, 0xFF475569);
    fill_rect(&mut pixels, 2, 29, 30, 30, 0xFF475569);
    fill_rect(&mut pixels, 2, 2, 3, 30, 0xFF475569);
    fill_rect(&mut pixels, 29, 2, 30, 30, 0xFF475569);

    // Snap layout tiles: left primary blue, two stacked right tiles
    fill_rect(&mut pixels, 5, 5, 16, 27, 0xFF3B82F6);
    fill_rect(&mut pixels, 18, 5, 27, 15, 0xFF93C5FD);
    fill_rect(&mut pixels, 18, 17, 27, 27, 0xFFCBD5E1);

    unsafe {
        let color_bmp = CreateBitmap(W, H, 1, 32, Some(pixels.as_ptr() as *const _));
        let mask_bits = vec![0u8; (W * H / 8) as usize];
        let mask_bmp = CreateBitmap(W, H, 1, 1, Some(mask_bits.as_ptr() as *const _));

        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let res = CreateIconIndirect(&ii).map_err(|e| format!("CreateIconIndirect failed: {e}"));
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        res
    }
}

pub fn show_tray_menu(hwnd: HWND, cfg: &AppConfig, can_undo: bool) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        let open_label = HSTRING::from(format!("Open Snap Layouts ({})", cfg.hotkey));
        let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_PICKER, &open_label);

        let undo_flags = if can_undo {
            MF_STRING
        } else {
            MF_STRING | MF_GRAYED
        };
        let _ = AppendMenuW(menu, undo_flags, IDM_UNDO_SNAP, w!("Undo Last Snap (Ctrl+Alt+U)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        if let Ok(sub) = CreatePopupMenu() {
            for (idx, layout) in cfg.layouts.iter().enumerate() {
                let flags = if layout.id == cfg.drag_snap_layout_id {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                };
                let item = HSTRING::from(format!("{} ({} zones)", layout.name, layout.zones.len()));
                let _ = AppendMenuW(sub, flags, IDM_LAYOUT_BASE + idx, &item);
            }
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                sub.0 as usize,
                w!("Active Drag-Snap Layout"),
            );
        }

        let drag_flags = if cfg.drag_snap_enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let drag_text = if cfg.drag_snap_require_shift {
            w!("Drag-to-Snap (Hold Shift)")
        } else {
            w!("Drag-to-Snap (Always Active)")
        };
        let _ = AppendMenuW(menu, drag_flags, IDM_TOGGLE_DRAG, drag_text);

        let hover_flags = if cfg.hover_maximize_enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let _ = AppendMenuW(
            menu,
            hover_flags,
            IDM_TOGGLE_HOVER,
            w!("Snap Layouts on Maximize Hover"),
        );

        let assist_flags = if cfg.snap_assist_enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let _ = AppendMenuW(
            menu,
            assist_flags,
            IDM_TOGGLE_ASSIST,
            w!("Snap Assist (Fill Remaining Zones)"),
        );

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_CONFIG, w!("Edit config.json..."));
        let _ = AppendMenuW(menu, MF_STRING, IDM_RELOAD_CONFIG, w!("Reload Config"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Exit WinControl"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

pub fn open_config_in_editor(path: &Path) {
    let hpath = HSTRING::from(path.to_string_lossy().as_ref());
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            &hpath,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn is_tray_left_click(lparam: isize) -> bool {
    (lparam as u32 & 0xFFFF) == WM_LBUTTONUP
}

pub fn is_tray_right_click(lparam: isize) -> bool {
    (lparam as u32 & 0xFFFF) == WM_RBUTTONUP
}
