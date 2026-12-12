//! Click-through acrylic window that sits under the zone overlay and blurs the hovered zone.
//! Uses the undocumented SetWindowCompositionAttribute (a layered window can't blur what is behind it).
use crate::layout::RectI32;
use std::ffi::c_void;
use windows::core::{s, w};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, GetStockObject, SetWindowRgn, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassW, SetWindowPos, HTTRANSPARENT, WM_NCHITTEST, WNDCLASSW, ShowWindow, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNA,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient_abgr: u32,
    animation_id: u32,
}
#[repr(C)]
struct CompositionAttrib {
    attrib: u32,
    data: *mut c_void,
    size: usize,
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Creates the (hidden) window and turns acrylic on. Falls back to a plain invisible window if unsupported.
pub unsafe fn create() -> Result<HWND, String> {
    let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
    // Black GDI paint has alpha 0, which DWM replaces with the acrylic backdrop.
    let cls = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: hinst.into(),
        hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
        lpszClassName: w!("WinControlAcrylic"),
        ..Default::default()
    };
    RegisterClassW(&cls);
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        w!("WinControlAcrylic"),
        w!(""),
        WS_POPUP,
        0,
        0,
        1,
        1,
        None,
        None,
        Some(hinst.into()),
        None,
    )
    .map_err(|e| format!("CreateWindowExW acrylic failed: {e}"))?;
    if let Ok(user32) = LoadLibraryW(w!("user32.dll")) {
        if let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) {
            type Set = unsafe extern "system" fn(HWND, *mut CompositionAttrib) -> i32;
            let f: Set = std::mem::transmute(f);
            // shortcut: 4 = ACCENT_ENABLE_ACRYLICBLURBEHIND, near-clear tint; revisit if blur looks washed out.
            let mut p = AccentPolicy { state: 4, flags: 0, gradient_abgr: 0x0100_0000, animation_id: 0 };
            let mut a = CompositionAttrib {
                attrib: 19, // WCA_ACCENT_POLICY
                data: &mut p as *mut _ as *mut c_void,
                size: std::mem::size_of::<AccentPolicy>(),
            };
            f(hwnd, &mut a);
        }
    }
    Ok(hwnd)
}

/// Shows the blur just under `below` (the zone overlay), over `screen` (virtual-screen px) with corner radius `r`, or hides it.
pub unsafe fn place(hwnd: HWND, below: HWND, screen: Option<RectI32>, r: f32) {
    let Some(z) = screen else {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return;
    };
    let (w, h) = (z.width(), z.height());
    let d = (r * 2.0).round() as i32;
    // The system owns the region after SetWindowRgn.
    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
    let _ = SetWindowPos(hwnd, Some(below), z.left, z.top, w, h, SWP_NOACTIVATE);
    SetWindowRgn(hwnd, Some(rgn), true);
    let _ = ShowWindow(hwnd, SW_SHOWNA);
}
