use crate::layout::RectI32;
use std::cell::{Cell, OnceCell};
use std::mem::size_of;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation2, UIA_ButtonControlTypeId};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, SendMessageTimeoutW, SetForegroundWindow, SetWindowPos,
    ShowWindow, WindowFromPoint, GA_ROOT, SET_WINDOW_POS_FLAGS, GWL_EXSTYLE, GWL_STYLE, HTMAXBUTTON, HWND_TOP,
    SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE, WM_NCHITTEST, WS_CHILD,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone)]
pub struct WindowEntry {
    pub hwnd: isize,
    pub title: String,
}

const IGNORED_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "TopLevelWindowForOverflowXamlIsland",
];

fn hwnd_from_isize(val: isize) -> HWND {
    HWND(val as *mut core::ffi::c_void)
}

pub fn get_window_title(hwnd_val: isize) -> String {
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_val);
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

pub fn get_window_class(hwnd_val: isize) -> String {
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_val);
        let mut buf = [0u16; 256];
        let copied = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

pub fn is_window_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            size_of::<u32>() as u32,
        );
        hr.is_ok() && cloaked != 0
    }
}

pub fn is_snappable_window(hwnd_val: isize) -> bool {
    if hwnd_val == 0 {
        return false;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_val);
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let own_pid = GetCurrentProcessId();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == own_pid {
            return false;
        }

        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if (style & WS_CHILD.0) != 0 {
            return false;
        }

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) != 0 {
            return false;
        }

        if is_window_cloaked(hwnd) {
            return false;
        }

        let title = get_window_title(hwnd_val);
        if title.trim().is_empty() {
            return false;
        }

        let class_name = get_window_class(hwnd_val);
        if IGNORED_CLASSES.iter().any(|&c| c == class_name) {
            return false;
        }

        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return false;
        }
        if (rc.right - rc.left) < 40 || (rc.bottom - rc.top) < 40 {
            return false;
        }

        true
    }
}

/// Returns the snappable top-level window whose maximize button is under (x, y).
/// Uses WM_NCHITTEST == HTMAXBUTTON, the same signal Windows 11 Snap Layouts relies on, so apps
/// with custom title bars that support Win11 snap (Chrome, Edge, VS Code...) are covered too.
pub fn max_button_under_cursor(x: i32, y: i32) -> Option<isize> {
    unsafe {
        let under = WindowFromPoint(POINT { x, y });
        if under.0.is_null() {
            return None;
        }
        let root = GetAncestor(under, GA_ROOT);
        if root.0.is_null() {
            return None;
        }
        // MAKELPARAM(x, y): receivers read signed 16-bit halves, so negative coords survive.
        let lparam = LPARAM((((y as u16 as u32) << 16) | (x as u16 as u32)) as isize);
        let mut result = 0usize;
        // Timeout + ABORTIFHUNG: a hung app under the cursor must not freeze our message loop.
        let ok = SendMessageTimeoutW(
            root,
            WM_NCHITTEST,
            WPARAM(0),
            lparam,
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut result),
        );
        let val = root.0 as isize;
        // ok == 0: hung or timed out, so don't probe it further.
        if ok.0 == 0 || !is_snappable_window(val) {
            return None;
        }
        (result as u32 == HTMAXBUTTON || custom_max_button(root, x, y)).then_some(val)
    }
}

thread_local! {
    static UIA: OnceCell<Option<IUIAutomation2>> = const { OnceCell::new() };
    /// Cursor at the previous poll; UIA is only asked once the cursor rests (two equal polls).
    static LAST: Cell<(isize, i32, i32)> = const { Cell::new((0, 0, 0)) };
    /// Last point UIA was asked about, so a resting cursor is probed once, not every poll.
    static ASKED: Cell<(isize, i32, i32)> = const { Cell::new((0, 0, 0)) };
    /// Custom maximize button found by UIA: (root, its screen rect), reused while the cursor stays on it.
    static FOUND: Cell<Option<(isize, RECT)>> = const { Cell::new(None) };
}

fn uia() -> Option<IUIAutomation2> {
    UIA.with(|c| {
        c.get_or_init(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let a: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            // Runs on our UI thread: a slow app must not stall it.
            let _ = a.SetConnectionTimeout(150);
            let _ = a.SetTransactionTimeout(150);
            Some(a)
        })
        .clone()
    })
}

/// Name or AutomationId of a maximize / restore caption button (WPF, WinUI, Electron, Qt...).
/// shortcut: English labels and ids only; apps that localize the button name are missed.
fn is_max_label(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    ["maximize", "maximise", "restore", "maxbutton", "max-button", "max_button"].iter().any(|k| s.contains(k))
}

/// Fallback for custom-drawn title bars that don't answer WM_NCHITTEST with HTMAXBUTTON: asks UI
/// Automation whether the element under the resting cursor is a maximize / restore button.
fn custom_max_button(root: HWND, x: i32, y: i32) -> bool {
    let key = (root.0 as isize, x, y);
    let resting = LAST.replace(key) == key;
    if let Some((h, r)) = FOUND.get() {
        if h == key.0 && x >= r.left && x < r.right && y >= r.top && y < r.bottom {
            return true;
        }
        FOUND.set(None);
    }
    unsafe {
        // Only the top strip of the window's right half: keeps cross-process UIA calls rare.
        let mut wr = RECT::default();
        if GetWindowRect(root, &mut wr).is_err() {
            return false;
        }
        let strip = 64 * GetDpiForWindow(root) as i32 / 96;
        if y - wr.top > strip || x < (wr.left + wr.right) / 2 || !resting || ASKED.replace(key) == key {
            return false;
        }
        let Some(el) = uia().and_then(|a| a.ElementFromPoint(POINT { x, y }).ok()) else {
            return false;
        };
        let button = el.CurrentControlType().is_ok_and(|t| t == UIA_ButtonControlTypeId);
        let label = |b: windows::core::Result<windows::core::BSTR>| b.is_ok_and(|b| is_max_label(&b.to_string()));
        if !button || !(label(el.CurrentName()) || label(el.CurrentAutomationId())) {
            return false;
        }
        if let Ok(r) = el.CurrentBoundingRectangle() {
            FOUND.set(Some((key.0, r)));
        }
        true
    }
}

pub fn get_foreground_snappable_window() -> Option<isize> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let val = hwnd.0 as isize;
        if is_snappable_window(val) {
            Some(val)
        } else {
            None
        }
    }
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<WindowEntry>);
    let val = hwnd.0 as isize;
    if is_snappable_window(val) && !IsIconic(hwnd).as_bool() {
        list.push(WindowEntry {
            hwnd: val,
            title: get_window_title(val),
        });
    }
    BOOL(1)
}

pub fn enumerate_snappable_windows() -> Vec<WindowEntry> {
    let mut windows = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut windows as *mut Vec<WindowEntry> as isize),
        );
    }
    windows
}

/// Computes the invisible DWM frame margins (shadow/resize borders) for `hwnd`.
fn get_invisible_borders(hwnd: HWND) -> (i32, i32, i32, i32) {
    unsafe {
        let mut win_rect = RECT::default();
        let mut frame_rect = RECT::default();
        if GetWindowRect(hwnd, &mut win_rect).is_err() {
            return (0, 0, 0, 0);
        }
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame_rect as *mut RECT as *mut core::ffi::c_void,
            size_of::<RECT>() as u32,
        );
        if hr.is_err() {
            return (0, 0, 0, 0);
        }
        (
            (frame_rect.left - win_rect.left).max(0),
            (frame_rect.top - win_rect.top).max(0),
            (win_rect.right - frame_rect.right).max(0),
            (win_rect.bottom - frame_rect.bottom).max(0),
        )
    }
}

/// Snaps `hwnd_val` so its visible DWM frame aligns with `target`.
/// Returns the window's previous `GetWindowRect` for Undo support.
pub fn snap_window_to_rect(hwnd_val: isize, target: RectI32, activate: bool) -> Result<RectI32, String> {
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_val);
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("Target window no longer exists".to_string());
        }

        // Mid-glide, undo should return to where it was heading, not to a frame of the animation.
        let prev_rect = crate::anim::window_target(hwnd).unwrap_or_else(|| window_rect(hwnd));

        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        let (bl, bt, br, bb) = get_invisible_borders(hwnd);
        let x = target.left - bl;
        let y = target.top - bt;
        let w = (target.width() + bl + br).max(100);
        let h = (target.height() + bt + bb).max(80);

        let flags = if activate {
            SWP_NOACTIVATE
        } else {
            SWP_NOZORDER | SWP_NOACTIVATE
        };
        let insert_after = if activate { Some(HWND_TOP) } else { None };

        glide(hwnd, insert_after, RectI32::new(x, y, x + w, y + h), flags)?;

        if activate {
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(prev_rect)
    }
}

pub fn restore_window_rect(hwnd_val: isize, rect: RectI32) -> Result<(), String> {
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_val);
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("Window no longer exists".to_string());
        }
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let to = RectI32::new(rect.left, rect.top, rect.left + rect.width().max(100), rect.top + rect.height().max(80));
        glide(hwnd, None, to, SWP_NOZORDER | SWP_NOACTIVATE)
    }
}

fn window_rect(hwnd: HWND) -> RectI32 {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut rc);
    }
    RectI32::new(rc.left, rc.top, rc.right, rc.bottom)
}

/// Springs `hwnd` from where it is to outer rect `to`. A zero-distance SetWindowPos first applies
/// the z-order and reports failures (e.g. an elevated window) before any animation starts.
fn glide(hwnd: HWND, insert_after: Option<HWND>, to: RectI32, flags: SET_WINDOW_POS_FLAGS) -> Result<(), String> {
    let from = window_rect(hwnd);
    unsafe { SetWindowPos(hwnd, insert_after, from.left, from.top, from.width(), from.height(), flags) }
        .map_err(|e| format!("SetWindowPos failed: {e}"))?;
    crate::anim::move_window(hwnd, from, to);
    Ok(())
}

/// The window's small icon, or 0. Borrowed from the window/class: never destroy it.
pub fn get_window_icon(hwnd_val: isize) -> isize {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassLongPtrW, GCLP_HICON, GCLP_HICONSM, ICON_BIG, ICON_SMALL, ICON_SMALL2, WM_GETICON,
    };
    let hwnd = hwnd_from_isize(hwnd_val);
    for kind in [ICON_SMALL2, ICON_SMALL, ICON_BIG] {
        let mut result = 0usize;
        let ok = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                30,
                Some(&mut result),
            )
        };
        if ok.0 != 0 && result != 0 {
            return result as isize;
        }
    }
    unsafe {
        let sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
        if sm != 0 {
            return sm as isize;
        }
        GetClassLongPtrW(hwnd, GCLP_HICON) as isize
    }
}

#[cfg(test)]
mod max_label_tests {
    use super::is_max_label;

    #[test]
    fn recognises_caption_button_labels() {
        for s in ["Maximize", "Restore Down", "PART_MaximizeButton", "titlebar-max-button", "Maximise"] {
            assert!(is_max_label(s), "{s}");
        }
        for s in ["Minimize", "Close", "Settings", ""] {
            assert!(!is_max_label(s), "{s}");
        }
    }
}
