use crate::anim::{self, Highlight};
use crate::config::{AppConfig, AUTO_DRAG_LAYOUT};
use crate::layout::RectI32;
use crate::monitor::{monitor_from_point, MonitorInfo};
use crate::renderer::{compute_menu_geometry, paint_menu, MenuAnchor, MenuGeometry, MenuIcon, MenuRow};
use crate::window_mgr::system_snap_enabled;
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, GetCursorPos, GetSystemMetrics,
    LoadCursorW, LoadImageW, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXSMICON, SM_CYSMICON,
    PostMessageW, RegisterClassW, SetForegroundWindow, SetWindowPos, HICON,
    HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNORMAL,
    WA_INACTIVE, WINDOW_EX_STYLE, WM_ACTIVATE, WM_APP, WM_COMMAND, WM_KEYDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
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
pub const IDM_TOGGLE_WIN_SNAP: usize = 1009;
pub const IDM_DRAG_AUTO: usize = 1010;
pub const IDM_LAYOUT_BASE: usize = 2000;

const TRAY_ICON_ID: u32 = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;

pub struct TrayIcon {
    hwnd: HWND,
}

impl TrayIcon {
    pub fn create(hwnd: HWND) -> Result<Self, String> {
        // At logon the shell can be too busy to accept the icon, so retry instead of giving up.
        for attempt in 1.. {
            match add_tray_icon(hwnd) {
                Ok(()) => break,
                // shortcut: after 10 tries only a TaskbarCreated broadcast brings the icon back.
                Err(e) if attempt == 10 => {
                    eprintln!("{e}");
                    break;
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
            }
        }
        Ok(Self { hwnd })
    }
}

/// Also called on "TaskbarCreated": a restarted Explorer forgets every tray icon.
pub fn add_tray_icon(hwnd: HWND) -> Result<(), String> {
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
        let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        // The shell keeps its own copy of the icon.
        let _ = DestroyIcon(hicon);
        if !added {
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }
    }
    Ok(())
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
        }
    }
}

/// Programmatically paints a crisp 32x32 ARGB Snap Layouts icon (no external .ico asset needed).
fn create_snap_tray_icon() -> Result<HICON, String> {
    // Icon resource 1 (src/icon/icon.ico, embedded by build.rs) has pixel-aligned small sizes;
    // LoadImageW picks the one matching the tray size instead of blurring a 512px image down.
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        LoadImageW(Some(hinst.into()), PCWSTR(1 as _), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .map_err(|e| format!("LoadImageW(icon) failed: {e}"))
    }
}

// ─── Custom-drawn tray menu (DESIGN.md "Tray Menu") ─────────────────────────
// Two layered popups (main + drag-layout submenu). Choosing an item posts the same WM_COMMAND ids
// to the control window that the stock Win32 menu used to send.

struct MenuPanel {
    hwnd: HWND,
    rows: Vec<MenuRow>,
    geom: MenuGeometry,
    hovered: Option<usize>,
    hl: Highlight,
}

impl MenuPanel {
    fn new(hwnd: HWND, rows: Vec<MenuRow>, geom: MenuGeometry) -> Self {
        Self { hwnd, rows, geom, hovered: None, hl: Highlight::default() }
    }

    fn paint(&self, monitor: &MonitorInfo) {
        let _ = paint_menu(self.hwnd, monitor, &self.geom, &self.rows, self.hl.rect());
    }

    fn hover(&mut self, idx: Option<usize>) {
        self.hovered = idx;
        self.hl.to(idx.map(|i| self.geom.items[i]));
    }

    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.geom
            .items
            .iter()
            .position(|r| r.contains(x, y))
            .filter(|&i| self.rows[i].is_actionable())
    }

    /// Next actionable row after `hovered` in direction `step` (+1 / -1), wrapping.
    fn step(&self, step: isize) -> Option<usize> {
        let n = self.rows.len() as isize;
        let mut i = self.hovered.map_or(if step > 0 { -1 } else { n }, |h| h as isize);
        for _ in 0..n {
            i = (i + step).rem_euclid(n);
            if self.rows[i as usize].is_actionable() {
                return Some(i as usize);
            }
        }
        None
    }
}

struct MenuState {
    ctrl: HWND,
    monitor: MonitorInfo,
    main: MenuPanel,
    sub_hwnd: HWND,
    sub_rows: Vec<MenuRow>,
    sub: Option<MenuPanel>,
    /// Keyboard focus is in the submenu.
    kb_sub: bool,
}

enum MenuAction {
    None,
    Close,
    Command(HWND, usize),
}

impl MenuState {
    fn open_sub(&mut self, parent_idx: usize, from_keyboard: bool) {
        if self.sub.is_none() {
            let item = self.main.geom.items[parent_idx];
            let (ox, oy) = (self.main.geom.screen_rect.left, self.main.geom.screen_rect.top);
            let anchor = RectI32::new(item.left + ox, item.top + oy, item.right + ox, item.bottom + oy);
            let geom = compute_menu_geometry(&self.monitor, &self.sub_rows, 240.0, MenuAnchor::Beside(anchor));
            let panel = MenuPanel::new(self.sub_hwnd, self.sub_rows.clone(), geom);
            anim::show(panel.hwnd, self.monitor.scale_px(8));
            panel.paint(&self.monitor);
            unsafe {
                let _ = SetWindowPos(panel.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE);
            }
            self.sub = Some(panel);
        }
        if from_keyboard {
            if let Some(sub) = self.sub.as_mut() {
                let idx = sub.rows.iter().position(|r| r.checked).or_else(|| sub.step(1));
                sub.hover(idx);
                sub.paint(&self.monitor);
            }
            self.kb_sub = true;
        }
    }

    fn close_sub(&mut self) {
        if let Some(sub) = self.sub.take() {
            anim::hide(sub.hwnd);
        }
        self.kb_sub = false;
    }

    fn set_hover(&mut self, in_sub: bool, idx: Option<usize>) {
        let monitor = &self.monitor;
        let panel = if in_sub { self.sub.as_mut() } else { Some(&mut self.main) };
        if let Some(p) = panel {
            if p.hovered != idx {
                p.hover(idx);
                p.paint(monitor);
            }
        }
    }

    fn on_mouse_move(&mut self, hwnd: HWND, x: i32, y: i32) {
        if hwnd == self.main.hwnd {
            let hit = self.main.hit(x, y);
            if hit.is_none() && self.sub.is_some() {
                return; // keep the submenu's parent highlighted while crossing gaps
            }
            self.set_hover(false, hit);
            match hit {
                Some(i) if self.main.rows[i].submenu => self.open_sub(i, false),
                Some(_) => self.close_sub(),
                None => {}
            }
        } else if let Some(sub) = self.sub.as_ref() {
            let hit = sub.hit(x, y);
            self.set_hover(true, hit);
            self.kb_sub = true;
        }
    }

    fn on_mouse_leave(&mut self, hwnd: HWND) {
        let in_sub = hwnd != self.main.hwnd;
        if in_sub || self.sub.is_none() {
            self.set_hover(in_sub, None);
        }
    }

    fn on_click(&mut self, hwnd: HWND, x: i32, y: i32) -> MenuAction {
        let in_sub = hwnd != self.main.hwnd;
        let panel = if in_sub { self.sub.as_ref() } else { Some(&self.main) };
        let Some(i) = panel.and_then(|p| p.hit(x, y)) else {
            return MenuAction::None;
        };
        if !in_sub && self.main.rows[i].submenu {
            self.open_sub(i, false);
            return MenuAction::None;
        }
        let rows = if in_sub { &self.sub_rows } else { &self.main.rows };
        MenuAction::Command(self.ctrl, rows[i].id)
    }

    fn on_key(&mut self, vk: u16) -> MenuAction {
        let in_sub = self.kb_sub && self.sub.is_some();
        let panel = if in_sub { self.sub.as_ref().unwrap() } else { &self.main };
        let hovered = panel.hovered;
        if vk == VK_ESCAPE.0 {
            if self.sub.is_some() {
                self.close_sub();
                return MenuAction::None;
            }
            return MenuAction::Close;
        }
        if vk == VK_DOWN.0 || vk == VK_UP.0 {
            let next = panel.step(if vk == VK_DOWN.0 { 1 } else { -1 });
            self.set_hover(in_sub, next);
        } else if vk == VK_RIGHT.0 && !in_sub {
            if let Some(i) = hovered.filter(|&i| self.main.rows[i].submenu) {
                self.open_sub(i, true);
            }
        } else if vk == VK_LEFT.0 && in_sub {
            self.close_sub();
        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
            let Some(i) = hovered else {
                return MenuAction::None;
            };
            if !in_sub && self.main.rows[i].submenu {
                self.open_sub(i, true);
            } else {
                let rows = if in_sub { &self.sub_rows } else { &self.main.rows };
                return MenuAction::Command(self.ctrl, rows[i].id);
            }
        }
        MenuAction::None
    }
}

thread_local! {
    static MENU: RefCell<Option<MenuState>> = const { RefCell::new(None) };
    static MENU_HWNDS: Cell<Option<(HWND, HWND)>> = const { Cell::new(None) };
}

/// None on re-entry (Show/SetWindowPos inside a state call can send messages back to the menu).
fn with_menu<R>(f: impl FnOnce(&mut MenuState) -> R) -> Option<R> {
    MENU.with(|c| c.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn close_menus() {
    let hwnds = MENU.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut s| s.take())
            .map(|s| (s.main.hwnd, s.sub.map(|p| p.hwnd)))
    });
    if let Some((main, sub)) = hwnds {
        sub.into_iter().chain([main]).for_each(anim::hide);
    }
}

/// One animation frame: steps the hover highlights and repaints what moved.
pub fn tick_animations(dt: f32) -> bool {
    with_menu(|st| {
        let mut busy = false;
        for p in std::iter::once(&mut st.main).chain(st.sub.as_mut()) {
            if p.hl.step(dt) {
                p.paint(&st.monitor);
                busy = true;
            }
        }
        busy
    })
    .unwrap_or(false)
}

fn run_menu_action(action: Option<MenuAction>) {
    match action {
        Some(MenuAction::Close) => close_menus(),
        Some(MenuAction::Command(ctrl, id)) => {
            close_menus();
            unsafe {
                let _ = PostMessageW(Some(ctrl), WM_COMMAND, WPARAM(id), LPARAM(0));
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn menu_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            with_menu(|st| st.on_mouse_move(hwnd, x, y));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_menu(|st| st.on_mouse_leave(hwnd));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            run_menu_action(with_menu(|st| st.on_click(hwnd, x, y)));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            run_menu_action(with_menu(|st| st.on_key(wparam.0 as u16)));
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 as u32 & 0xFFFF) == WA_INACTIVE {
                close_menus();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Creates the two menu windows on first use (main menu, and a never-activated submenu).
fn menu_windows() -> Option<(HWND, HWND)> {
    if let Some(h) = MENU_HWNDS.with(|c| c.get()) {
        return Some(h);
    }
    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        let cls = WNDCLASSW {
            lpfnWndProc: Some(menu_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("WinControlMenu"),
            ..Default::default()
        };
        RegisterClassW(&cls);
        let make = |ex: WINDOW_EX_STYLE| {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | ex,
                w!("WinControlMenu"),
                w!("WinControl"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
            .ok()
        };
        let pair = (make(WINDOW_EX_STYLE(0))?, make(WS_EX_NOACTIVATE)?);
        MENU_HWNDS.with(|c| c.set(Some(pair)));
        Some(pair)
    }
}

pub fn show_tray_menu(hwnd: HWND, cfg: &AppConfig, can_undo: bool) {
    close_menus();
    let Some((main_hwnd, sub_hwnd)) = menu_windows() else {
        return;
    };
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let Some(monitor) = monitor_from_point(pt.x, pt.y) else {
        return;
    };

    let check = |id: usize, label: &str, on: bool| {
        let mut r = MenuRow::item(id, label, "", MenuIcon::None);
        r.checked = on;
        r
    };
    let mut open = MenuRow::item(IDM_OPEN_PICKER, "Open snap layouts", &cfg.hotkey, MenuIcon::Layout);
    open.bold = true;
    let mut undo = MenuRow::item(IDM_UNDO_SNAP, "Undo last snap", "Ctrl+Alt+U", MenuIcon::Undo);
    undo.enabled = can_undo;
    let auto = cfg.drag_snap_layout_id == AUTO_DRAG_LAYOUT;
    let active = if auto {
        "Auto"
    } else {
        cfg.layouts.iter().find(|l| l.id == cfg.drag_snap_layout_id).map_or("", |l| l.name.as_str())
    };
    let mut drag_layout = MenuRow::item(0, "Drag layout", active, MenuIcon::None);
    drag_layout.submenu = true;
    let mut exit = MenuRow::item(IDM_EXIT, "Exit WinControl", "", MenuIcon::None);
    exit.danger = true;
    let drag_label = if cfg.drag_snap_require_shift { "Snap while Shift-dragging" } else { "Snap while dragging" };
    let rows = vec![
        open,
        undo,
        MenuRow::separator(),
        drag_layout,
        check(IDM_TOGGLE_DRAG, drag_label, cfg.drag_snap_enabled),
        check(IDM_TOGGLE_HOVER, "Show layouts on Maximize hover", cfg.hover_maximize_enabled),
        check(IDM_TOGGLE_ASSIST, "Suggest windows after snapping", cfg.snap_assist_enabled),
        check(IDM_TOGGLE_WIN_SNAP, "Windows built-in snap", system_snap_enabled()),
        MenuRow::separator(),
        MenuRow::item(IDM_OPEN_CONFIG, "Edit settings file", "", MenuIcon::File),
        MenuRow::item(IDM_RELOAD_CONFIG, "Reload settings", "", MenuIcon::Reload),
        MenuRow::separator(),
        exit,
    ];
    let mut auto_row = check(IDM_DRAG_AUTO, "Auto", auto);
    auto_row.value = "by window count".into();
    let sub_rows = std::iter::once(auto_row)
        .chain(
            cfg.layouts
                .iter()
                .enumerate()
                .map(|(idx, l)| check(IDM_LAYOUT_BASE + idx, &l.name, l.id == cfg.drag_snap_layout_id))
                .map(|mut r| {
                    r.value = format!("{} zones", cfg.layouts[r.id - IDM_LAYOUT_BASE].zones.len());
                    r
                }),
        )
        .collect();

    let geom = compute_menu_geometry(&monitor, &rows, 316.0, MenuAnchor::AboveLeftOf(pt.x, pt.y));
    let main = MenuPanel::new(main_hwnd, rows, geom);
    anim::show(main_hwnd, monitor.scale_px(8));
    main.paint(&monitor);
    let state = MenuState { ctrl: hwnd, monitor, main, sub_hwnd, sub_rows, sub: None, kb_sub: false };
    if MENU.with(|c| c.try_borrow_mut().map(|mut s| *s = Some(state)).is_err()) {
        return;
    }
    unsafe {
        let _ = SetWindowPos(main_hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(main_hwnd);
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

#[cfg(test)]
mod icon_tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP, HGDIOBJ};
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    #[test]
    fn tray_icon_loads_from_resource_at_small_icon_size() {
        let hicon = create_snap_tray_icon().unwrap();
        unsafe {
            let mut ii = ICONINFO::default();
            GetIconInfo(hicon, &mut ii).unwrap();
            let mut bm = BITMAP::default();
            GetObjectW(HGDIOBJ(ii.hbmColor.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
            assert_eq!(bm.bmWidth, GetSystemMetrics(SM_CXSMICON));
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
            let _ = DestroyIcon(hicon);
        }
    }
}
