use crate::acrylic;
use crate::anim::{self, Highlight};
use crate::config::{
    config_file_path, load_or_create_config, parse_hotkey, save_config, AppConfig, AUTO_DRAG_LAYOUT,
};
use crate::layout::{NormZone, carve_around, compute_zone_rects, edge_layout_id, fit_in_area, hit_test_zone, Layout, RectI32};
use crate::monitor::{monitor_from_point, monitor_from_window, MonitorInfo};
use crate::renderer::{
    compute_assist_geometry, compute_picker_geometry, paint_picker, paint_snap_assist,
    paint_zone_overlay, AssistItemHit, GdiPlusGuard, PickerGeometry,
};
use crate::tray::{
    add_tray_icon, is_tray_left_click, is_tray_right_click, open_config_in_editor, show_tray_menu, TrayIcon,
    IDM_EXIT, IDM_LAYOUT_BASE, IDM_OPEN_CONFIG, IDM_OPEN_PICKER, IDM_RELOAD_CONFIG,
    IDM_DRAG_AUTO, IDM_TOGGLE_ASSIST, IDM_TOGGLE_DRAG, IDM_TOGGLE_HOVER, IDM_TOGGLE_WIN_SNAP, IDM_UNDO_SNAP,
    WM_TRAY_CALLBACK,
};
use crate::window_mgr::{
    enumerate_snappable_windows, frame_rect, get_foreground_snappable_window, get_window_title,
    is_snappable_window, max_button_under_cursor, maximized_caption_under, maximize_window, move_window_to, restore_window_rect, set_system_snap, snap_window_to_rect,
    system_snap_enabled, tear_off_maximized, WindowEntry,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::LazyLock;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, GetSystemMetrics, PostMessageW, SetWindowsHookExW,
    ChangeWindowMessageFilterEx, MSGFLT_ALLOW, RegisterWindowMessageW, UnhookWindowsHookEx, HHOOK, MSLLHOOKSTRUCT, SM_CXDRAG, SM_CYDRAG, WH_MOUSE_LL, WM_APP, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    KillTimer, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, SetWindowPos,
    TranslateMessage, CW_USEDEFAULT, EVENT_SYSTEM_MOVESIZEEND,
    EVENT_SYSTEM_MOVESIZESTART, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_ACTIVATE, WM_COMMAND, WM_DESTROY,
    WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const HOTKEY_PICKER: i32 = 1;
const HOTKEY_UNDO: i32 = 2;
const HOTKEY_SNAP_LEFT: i32 = 3;
const HOTKEY_SNAP_RIGHT: i32 = 4;

const TIMER_DRAG_POLL: usize = 101;
const TIMER_HOVER_POLL: usize = 102;
const TIMER_FIT: usize = 103;
const TIMER_PRESS: usize = 104;
/// How close to a screen edge the pointer must be for the edge layouts (96-DPI px).
const DRAG_EDGE_PX: i32 = 24;
/// How close to a monitor's top the pointer must be to maximize on drop (96-DPI px).
const DRAG_TOP_PX: i32 = 6;
/// Layout id of the drag-to-top maximize preview.
const MAXIMIZE_ID: &str = "maximize";
/// The control window, for the low-level mouse hook (which runs outside any state borrow).
static CTRL_HWND: AtomicIsize = AtomicIsize::new(0);
/// Posted by the mouse hook on pointer moves while we carry a pulled-down window.
const WM_CARRY_MOVE: u32 = WM_APP + 3;
/// Posted by the mouse hook on a press on a maximized window's title bar: wparam = hwnd, lparam = MAKELPARAM(x, y).
const WM_CAPTION_PRESS: u32 = WM_APP + 2;
/// We are carrying a pulled-down window / a WM_CARRY_MOVE is already queued.
static CARRYING: AtomicBool = AtomicBool::new(false);
static CARRY_QUEUED: AtomicBool = AtomicBool::new(false);
const HOVER_OPEN_DELAY: Duration = Duration::from_millis(400);
const HOVER_CLOSE_DELAY: Duration = Duration::from_millis(300);
const WA_INACTIVE: u32 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
struct DragRenderKey {
    hmonitor: isize,
    hovered_zone: Option<usize>,
    layout_id: String,
}

struct DragSession {
    hwnd: isize,
    active_overlay: bool,
    last_render: Option<DragRenderKey>,
    hovered_zone: Option<usize>,
    monitor: Option<MonitorInfo>,
    /// Layout picked for the monitor under the cursor (hmonitor), kept for the whole drag.
    layout: Option<(isize, Layout)>,
    /// Windows snap is off, so we do its drag-to-top-edge maximize.
    top_max: bool,
}

struct PickerSession {
    target_hwnd: isize,
    target_title: String,
    monitor: MonitorInfo,
    geom: PickerGeometry,
    hovered: Option<(usize, usize)>,
    tile_hl: Highlight,
    zone_hl: Highlight,
    /// Opened by hovering a maximize button: not focused, closes when the cursor leaves.
    hover_mode: bool,
}

struct AssistSession {
    monitor: MonitorInfo,
    layout: Layout,
    zone_rects: Vec<RectI32>,
    filled_zones: Vec<usize>,
    used_hwnds: Vec<isize>,
    candidates: Vec<WindowEntry>,
    screen_rect: RectI32,
    hits: Vec<AssistItemHit>,
    /// "Leave empty" button; `hovered_idx == Some(hits.len())` means it is hovered.
    leave: RectI32,
    hovered_idx: Option<usize>,
    hl: Highlight,
}

impl AssistSession {
    fn hover(&mut self, idx: Option<usize>) {
        self.hovered_idx = idx;
        let rect = idx.map(|i| self.hits.get(i).map_or(self.leave, |h| h.local_rect));
        self.hl.to(rect);
    }

    fn paint(&self, hwnd: HWND) {
        let space = (self.filled_zones.len() + 1, self.zone_rects.len());
        let _ = paint_snap_assist(
            hwnd,
            &self.monitor,
            self.screen_rect,
            &self.candidates,
            &self.hits,
            self.leave,
            self.hl.rect(),
            space,
        );
    }
}

/// What the zone overlay shows; `hl` is the hovered zone's morphing highlight.
struct ZoneView {
    monitor: MonitorInfo,
    layout: Layout,
    hovered: Option<usize>,
    show_all: bool,
    hl: Highlight,
}

enum OverlayMode {
    Closed,
    Picker(PickerSession),
    Assist(AssistSession),
}

struct AppState {
    config_path: PathBuf,
    config: AppConfig,
    hwnd_ctrl: HWND,
    hwnd_zone: HWND,
    hwnd_blur: HWND,
    hwnd_picker: HWND,
    drag: Option<DragSession>,
    zone: Option<ZoneView>,
    mode: OverlayMode,
    undo_stack: Vec<(isize, RectI32)>,
    /// Where each snapped window was put, and whether it was too big for its zone.
    snapped: Vec<Snapped>,
    /// Just-snapped windows waiting for their glide to settle: (hwnd, quiet ticks).
    fit_pending: Vec<(isize, u8)>,
    /// Window whose maximize button the cursor is resting on, and since when.
    hover: Option<(isize, Instant)>,
    /// Maximized window pressed on its title bar (Windows snap off), and where.
    press: Option<(isize, i32, i32)>,
    /// Pulled-down window following the pointer, and the pointer's offset from its top-left.
    carry: Option<(isize, i32, i32)>,
    /// Mouse hook for pulling maximized windows down; installed only while Windows snap is off.
    mouse_hook: Option<HHOOK>,
    /// When the cursor left a hover-opened picker (closes after HOVER_CLOSE_DELAY).
    hover_left_at: Option<Instant>,
}

struct Snapped {
    hwnd: isize,
    rect: RectI32,
    oversized: bool,
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

/// Returns None on re-entry: ShowWindow/SetForegroundWindow inside a state call send WM_ACTIVATE
/// synchronously back to our own wndprocs, and a second borrow_mut would panic (= abort in extern fn).
fn with_state<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP_STATE.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        borrow.as_mut().map(f)
    })
}

/// One animation frame for the picker, Snap Assist and zone overlay (called by `anim`).
pub fn tick_animations(dt: f32) -> bool {
    with_state(|st| st.tick(dt)).unwrap_or(false)
}

fn cursor_pos() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

fn is_key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

impl AppState {
    fn hide_zone_overlay(&mut self) {
        self.zone = None;
        anim::hide(self.hwnd_zone);
        unsafe { acrylic::place(self.hwnd_blur, self.hwnd_zone, None, 0.0) };
    }

    fn close_all_overlays(&mut self) {
        self.mode = OverlayMode::Closed;
        self.hide_zone_overlay();
        anim::hide(self.hwnd_picker);
    }

    /// Shows `layout`'s zones; on the same monitor the hovered-zone highlight morphs from where it was.
    fn show_zones(&mut self, monitor: MonitorInfo, layout: Layout, hovered: Option<usize>, show_all: bool) {
        let wa = monitor.work_area;
        let rects = compute_zone_rects(
            RectI32::new(0, 0, wa.width(), wa.height()),
            &layout,
            monitor.scale_px(self.config.outer_margin_px),
            monitor.scale_px(self.config.gap_px),
        );
        let mut hl = match self.zone.take() {
            Some(z) if z.monitor.hmonitor == monitor.hmonitor => z.hl,
            _ => Highlight::default(),
        };
        hl.to(hovered.and_then(|i| rects.get(i).copied()));
        self.zone = Some(ZoneView { monitor, layout, hovered, show_all, hl });
        anim::show(self.hwnd_zone, 0);
        self.paint_zones();
        unsafe {
            let _ = SetWindowPos(
                self.hwnd_zone,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn paint_zones(&self) {
        if let Some(z) = &self.zone {
            let _ = paint_zone_overlay(
                self.hwnd_zone,
                &z.monitor,
                &z.layout,
                self.config.gap_px,
                self.config.outer_margin_px,
                z.hovered,
                z.hl.rect(),
                z.show_all,
            );
            let hl = z.hl.rect().map(|r| {
                let wa = z.monitor.work_area;
                RectI32::new(wa.left + r.left, wa.top + r.top, wa.left + r.right, wa.top + r.bottom)
            });
            unsafe { acrylic::place(self.hwnd_blur, self.hwnd_zone, hl, 8.0 * z.monitor.dpi_scale) };
        }
    }

    fn paint_panel(&self) {
        match &self.mode {
            OverlayMode::Picker(s) => {
                let _ = paint_picker(
                    self.hwnd_picker,
                    &s.monitor,
                    &self.config.layouts,
                    &s.target_title,
                    s.tile_hl.rect(),
                    s.zone_hl.rect(),
                    &s.geom,
                );
            }
            OverlayMode::Assist(s) => s.paint(self.hwnd_picker),
            OverlayMode::Closed => {}
        }
    }

    /// Moves the picker's hover (tile + zone highlights morph to it) and previews that zone.
    fn set_picker_hover(&mut self, next: Option<(usize, usize)>) {
        let OverlayMode::Picker(s) = &mut self.mode else {
            return;
        };
        s.hovered = next;
        s.tile_hl.to(next.and_then(|(li, _)| s.geom.tiles.get(li).copied()));
        let zone = next.and_then(|h| s.geom.zone_hits.iter().find(|z| (z.layout_idx, z.zone_idx) == h));
        s.zone_hl.to(zone.map(|z| z.local_rect));
        let monitor = s.monitor.clone();
        self.paint_panel();
        match next.and_then(|(li, zi)| Some((self.config.layouts.get(li)?.clone(), zi))) {
            Some((layout, zi)) => self.show_zones(monitor, layout, Some(zi), false),
            None => self.hide_zone_overlay(),
        }
    }

    /// One animation frame: steps every highlight and repaints what moved.
    fn tick(&mut self, dt: f32) -> bool {
        let zones = self.zone.as_mut().is_some_and(|z| z.hl.step(dt));
        if zones {
            self.paint_zones();
        }
        let panel = match &mut self.mode {
            OverlayMode::Picker(s) => s.tile_hl.step(dt) | s.zone_hl.step(dt),
            OverlayMode::Assist(s) => s.hl.step(dt),
            OverlayMode::Closed => false,
        };
        if panel {
            self.paint_panel();
        }
        zones || panel
    }

    fn snap_and_record(&mut self, hwnd: isize, target_rect: RectI32, activate: bool) -> bool {
        match snap_window_to_rect(hwnd, target_rect, activate) {
            Ok(prev) => {
                self.record_snap(hwnd, target_rect, false);
                self.fit_pending.retain(|&(h, _)| h != hwnd);
                self.fit_pending.push((hwnd, 0));
                unsafe {
                    let _ = SetTimer(Some(self.hwnd_ctrl), TIMER_FIT, 100, None);
                }
                self.undo_stack.push((hwnd, prev));
                if self.undo_stack.len() > 32 {
                    self.undo_stack.remove(0);
                }
                true
            }
            Err(_) => false,
        }
    }

    fn record_snap(&mut self, hwnd: isize, rect: RectI32, oversized: bool) {
        self.snapped.retain(|s| s.hwnd != hwnd);
        self.snapped.push(Snapped { hwnd, rect, oversized });
    }

    /// Snapped windows still sitting where we put them (the user hasn't moved them since).
    fn in_place(&self, except: isize) -> Vec<(isize, RectI32, bool)> {
        let near = |a: i32, b: i32| (a - b).abs() <= 2; // DPI-virtualized apps can round by a pixel
        self.snapped
            .iter()
            .filter(|s| s.hwnd != except && anim::window_target(HWND(s.hwnd as *mut _)).is_none())
            .filter(|s| {
                frame_rect(s.hwnd).is_some_and(|f| {
                    near(f.left, s.rect.left) && near(f.top, s.rect.top) && near(f.right, s.rect.right) && near(f.bottom, s.rect.bottom)
                })
            })
            .map(|s| (s.hwnd, s.rect, s.oversized))
            .collect()
    }

    /// Two quiet ticks after a snapped window's glide ends (its last async SetWindowPos has
    /// landed), checks whether it actually fit its zone.
    fn on_fit_timer(&mut self) {
        let mut ready = Vec::new();
        self.fit_pending.retain_mut(|(h, quiet)| {
            if anim::window_target(HWND(*h as *mut _)).is_some() {
                *quiet = 0;
                return true;
            }
            *quiet += 1;
            if *quiet < 2 {
                return true;
            }
            ready.push(*h);
            false
        });
        if self.fit_pending.is_empty() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd_ctrl), TIMER_FIT);
            }
        }
        for hwnd in ready {
            self.fit_snapped(hwnd);
        }
    }

    /// An app that refused to shrink to its zone is kept on screen (above the taskbar) and the
    /// other snapped windows it now covers shrink to make room. A window that fits steps around
    /// any oversized window already there.
    fn fit_snapped(&mut self, hwnd: isize) {
        let Some(zone) = self.snapped.iter().find(|s| s.hwnd == hwnd).map(|s| s.rect) else {
            return;
        };
        let (Some(frame), Some(monitor)) = (frame_rect(hwnd), monitor_from_window(hwnd)) else {
            return;
        };
        let gap = monitor.scale_px(self.config.gap_px);
        let others = self.in_place(hwnd);

        if frame.width() <= zone.width() && frame.height() <= zone.height() {
            let mut r = zone;
            for (_, o, _) in others.iter().filter(|o| o.2) {
                match carve_around(r, *o, gap) {
                    Some(c) => r = c,
                    None => return, // fully covered: leave it where the user put it
                }
            }
            if r != zone && snap_window_to_rect(hwnd, r, false).is_ok() {
                self.record_snap(hwnd, r, false);
            }
            return;
        }

        let area = monitor.work_area.inset(monitor.scale_px(self.config.outer_margin_px));
        let big = fit_in_area(zone, frame.width(), frame.height(), area);
        if big != frame && snap_window_to_rect(hwnd, big, false).is_err() {
            return;
        }
        self.record_snap(hwnd, big, true);
        // shortcut: a neighbour that is itself too big to shrink stays overlapped; would need fitting the whole layout at once.
        for (h, r, _) in others {
            if let Some(c) = carve_around(r, big, gap).filter(|c| *c != r) {
                if snap_window_to_rect(h, c, false).is_ok() {
                    self.record_snap(h, c, false);
                }
            }
        }
    }

    fn undo_last_snap(&mut self) {
        while let Some((hwnd, prev)) = self.undo_stack.pop() {
            if restore_window_rect(hwnd, prev).is_ok() {
                break;
            }
        }
    }

    fn quick_snap_half(&mut self, left_side: bool) {
        let Some(hwnd) = get_foreground_snappable_window() else {
            return;
        };
        let Some(monitor) = monitor_from_window(hwnd) else {
            return;
        };
        let split = Layout {
            id: "quick-split".to_string(),
            name: "Quick Split".to_string(),
            description: String::new(),
            zones: vec![
                crate::layout::NormZone::new(0.0, 0.0, 0.5, 1.0),
                crate::layout::NormZone::new(0.5, 0.0, 0.5, 1.0),
            ],
        };
        let rects = compute_zone_rects(
            monitor.work_area,
            &split,
            monitor.scale_px(self.config.outer_margin_px),
            monitor.scale_px(self.config.gap_px),
        );
        let idx = if left_side { 0 } else { 1 };
        if let Some(rect) = rects.get(idx) {
            self.snap_and_record(hwnd, *rect, true);
        }
    }

    fn open_picker(&mut self) {
        let target_hwnd = get_foreground_snappable_window().or_else(|| {
            enumerate_snappable_windows()
                .into_iter()
                .map(|w| w.hwnd)
                .next()
        });
        if let Some(target_hwnd) = target_hwnd {
            self.open_picker_for(target_hwnd, None);
        }
    }

    /// `hover_anchor` = cursor position on a maximize button: anchors the panel there and
    /// opens it without focus (a timer can't take foreground anyway due to the foreground lock).
    fn open_picker_for(&mut self, target_hwnd: isize, hover_anchor: Option<(i32, i32)>) {
        let (cx, cy) = cursor_pos();
        let Some(monitor) =
            monitor_from_window(target_hwnd).or_else(|| monitor_from_point(cx, cy))
        else {
            return;
        };

        let hover_mode = hover_anchor.is_some();
        let target_title = get_window_title(target_hwnd);
        let geom = compute_picker_geometry(&monitor, &self.config.layouts, hover_anchor);
        // Hover flyout starts with nothing selected so no full-screen preview flashes up.
        let hovered = if hover_mode {
            None
        } else {
            geom.zone_hits.first().map(|h| (h.layout_idx, h.zone_idx))
        };

        self.hover = None;
        self.hover_left_at = None;
        anim::show(self.hwnd_picker, monitor.scale_px(8));
        self.mode = OverlayMode::Picker(PickerSession {
            target_hwnd,
            target_title,
            monitor,
            geom,
            hovered: None,
            tile_hl: Highlight::default(),
            zone_hl: Highlight::default(),
            hover_mode,
        });
        self.set_picker_hover(hovered);

        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(
                self.hwnd_picker,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                if hover_mode { flags | SWP_NOACTIVATE } else { flags },
            );
            if !hover_mode {
                let _ = SetForegroundWindow(self.hwnd_picker);
            }
        }
    }

    /// Whether this tick needs a maximize-button hit test (done by the caller, outside the borrow).
    fn hover_needs_hit_test(&self) -> bool {
        self.config.hover_maximize_enabled
            && self.drag.is_none()
            && !is_key_down(VK_LBUTTON.0)
            && match &self.mode {
                OverlayMode::Closed => true,
                OverlayMode::Picker(s) => s.hover_mode,
                OverlayMode::Assist(_) => false,
            }
    }

    fn on_hover_poll(&mut self, cx: i32, cy: i32, hit: Option<isize>) {
        let now = Instant::now();
        let over_hover_picker = match &self.mode {
            OverlayMode::Closed => None,
            OverlayMode::Picker(s) if s.hover_mode => {
                Some(s.geom.screen_rect.contains(cx, cy) || hit == Some(s.target_hwnd))
            }
            _ => {
                self.hover = None;
                return;
            }
        };

        if let Some(over) = over_hover_picker {
            if over {
                self.hover_left_at = None;
            } else if now.duration_since(*self.hover_left_at.get_or_insert(now)) >= HOVER_CLOSE_DELAY
            {
                self.close_all_overlays();
            }
            return;
        }

        match (hit, self.hover) {
            (Some(h), Some((prev, since))) if h == prev => {
                if now.duration_since(since) >= HOVER_OPEN_DELAY {
                    self.open_picker_for(h, Some((cx, cy)));
                }
            }
            _ => self.hover = hit.map(|h| (h, now)),
        }
    }

    fn commit_picker_selection(&mut self, layout_idx: usize, zone_idx: usize) {
        let OverlayMode::Picker(session) = std::mem::replace(&mut self.mode, OverlayMode::Closed)
        else {
            return;
        };

        let Some(layout) = self.config.layouts.get(layout_idx).cloned() else {
            self.close_all_overlays();
            return;
        };
        let monitor = session.monitor.clone();
        let zone_rects = compute_zone_rects(
            monitor.work_area,
            &layout,
            monitor.scale_px(self.config.outer_margin_px),
            monitor.scale_px(self.config.gap_px),
        );
        let Some(target_rect) = zone_rects.get(zone_idx).copied() else {
            self.close_all_overlays();
            return;
        };

        // The zone overlay stays up: Snap Assist morphs its highlight on to the next empty zone.
        anim::hide(self.hwnd_picker);
        self.snap_and_record(session.target_hwnd, target_rect, true);

        if self.config.snap_assist_enabled && layout.zones.len() > 1 {
            let filled = vec![zone_idx];
            let used = vec![session.target_hwnd];
            self.open_snap_assist(monitor, layout, zone_rects, filled, used);
        } else {
            self.hide_zone_overlay();
        }
    }

    fn open_snap_assist(
        &mut self,
        monitor: MonitorInfo,
        layout: Layout,
        zone_rects: Vec<RectI32>,
        filled_zones: Vec<usize>,
        used_hwnds: Vec<isize>,
    ) {
        let next_zone_idx = (0..zone_rects.len()).find(|i| !filled_zones.contains(i));
        let Some(next_idx) = next_zone_idx else {
            self.close_all_overlays();
            return;
        };

        let candidates: Vec<WindowEntry> = enumerate_snappable_windows()
            .into_iter()
            .filter(|w| !used_hwnds.contains(&w.hwnd))
            .take(6)
            .collect();

        if candidates.is_empty() {
            self.close_all_overlays();
            return;
        }

        let target_zone = zone_rects[next_idx];
        let (screen_rect, hits, leave) = compute_assist_geometry(&monitor, target_zone, &candidates);
        self.show_zones(monitor.clone(), layout.clone(), Some(next_idx), false);
        let slide = monitor.scale_px(8);
        let mut session = AssistSession {
            monitor,
            layout,
            zone_rects,
            filled_zones,
            used_hwnds,
            candidates,
            screen_rect,
            hits,
            leave,
            hovered_idx: None,
            hl: Highlight::default(),
        };
        session.hover(Some(0));
        anim::show(self.hwnd_picker, slide);
        self.mode = OverlayMode::Assist(session);
        self.paint_panel();

        unsafe {
            let _ = SetWindowPos(
                self.hwnd_picker,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.hwnd_picker);
        }
    }

    fn commit_assist_selection(&mut self, item_idx: usize) {
        let OverlayMode::Assist(mut session) =
            std::mem::replace(&mut self.mode, OverlayMode::Closed)
        else {
            return;
        };

        let Some(win) = session.candidates.get(item_idx).cloned() else {
            self.close_all_overlays();
            return;
        };
        let Some(next_idx) =
            (0..session.zone_rects.len()).find(|i| !session.filled_zones.contains(i))
        else {
            self.close_all_overlays();
            return;
        };

        let rect = session.zone_rects[next_idx];
        // Hidden and reshown in one go: the panel springs in afresh over the next zone.
        anim::hide(self.hwnd_picker);
        self.snap_and_record(win.hwnd, rect, true);

        session.filled_zones.push(next_idx);
        session.used_hwnds.push(win.hwnd);
        self.open_snap_assist(
            session.monitor,
            session.layout,
            session.zone_rects,
            session.filled_zones,
            session.used_hwnds,
        );
    }

    fn handle_picker_mouse_move(&mut self, local_x: i32, local_y: i32) {
        match &mut self.mode {
            OverlayMode::Picker(session) => {
                let next = session
                    .geom
                    .zone_hits
                    .iter()
                    .find(|h| h.local_rect.contains(local_x, local_y))
                    .map(|h| (h.layout_idx, h.zone_idx))
                    // In the gaps between zones and tiles keep the current zone, so the highlights
                    // (and the on-screen preview) morph to the next layout's zone instead of
                    // vanishing and popping back in.
                    .or_else(|| {
                        let grid = session.geom.tiles.iter().fold(RectI32::new(i32::MAX, i32::MAX, i32::MIN, i32::MIN), |g, t| {
                            RectI32::new(g.left.min(t.left), g.top.min(t.top), g.right.max(t.right), g.bottom.max(t.bottom))
                        });
                        session.hovered.filter(|_| grid.contains(local_x, local_y))
                    });
                if next != session.hovered {
                    self.set_picker_hover(next);
                }
            }
            OverlayMode::Assist(session) => {
                let next = session
                    .hits
                    .iter()
                    .position(|h| h.local_rect.contains(local_x, local_y))
                    .or_else(|| session.leave.contains(local_x, local_y).then_some(session.hits.len()));
                if next != session.hovered_idx {
                    session.hover(next);
                    session.paint(self.hwnd_picker);
                }
            }
            OverlayMode::Closed => {}
        }
    }

    fn handle_picker_click(&mut self, local_x: i32, local_y: i32) {
        let action = match &self.mode {
            OverlayMode::Picker(session) => session
                .geom
                .zone_hits
                .iter()
                .find(|h| h.local_rect.contains(local_x, local_y))
                .map(|h| (0usize, h.layout_idx, h.zone_idx)),
            OverlayMode::Assist(session) => session
                .hits
                .iter()
                .position(|h| h.local_rect.contains(local_x, local_y))
                .map(|idx| (1usize, idx, 0usize))
                .or_else(|| session.leave.contains(local_x, local_y).then_some((2, 0, 0))),
            OverlayMode::Closed => None,
        };
        if let Some((kind, a, b)) = action {
            match kind {
                0 => self.commit_picker_selection(a, b),
                1 => self.commit_assist_selection(a),
                _ => self.close_all_overlays(),
            }
        }
    }

    fn handle_picker_keydown(&mut self, vk: u16) {
        if vk == VK_ESCAPE.0 {
            self.close_all_overlays();
            return;
        }

        match &mut self.mode {
            OverlayMode::Picker(session) => {
                let n_hits = session.geom.zone_hits.len();
                if n_hits == 0 {
                    return;
                }
                if vk == VK_RETURN.0 {
                    if let Some((li, zi)) = session.hovered {
                        self.commit_picker_selection(li, zi);
                    }
                    return;
                }
                // Number keys 1-9 select layout index directly
                if (b'1' as u16..=b'9' as u16).contains(&vk) {
                    let target_layout = (vk - b'1' as u16) as usize;
                    if target_layout < self.config.layouts.len() {
                        self.set_picker_hover(Some((target_layout, 0)));
                    }
                    return;
                }

                let cur_pos = session
                    .hovered
                    .and_then(|(li, zi)| {
                        session
                            .geom
                            .zone_hits
                            .iter()
                            .position(|h| h.layout_idx == li && h.zone_idx == zi)
                    })
                    .unwrap_or(0);

                let next_pos = if vk == VK_RIGHT.0 || vk == VK_DOWN.0 {
                    (cur_pos + 1) % n_hits
                } else if vk == VK_LEFT.0 || vk == VK_UP.0 {
                    (cur_pos + n_hits - 1) % n_hits
                } else {
                    return;
                };

                let next_hit = &session.geom.zone_hits[next_pos];
                let next = Some((next_hit.layout_idx, next_hit.zone_idx));
                self.set_picker_hover(next);
            }
            OverlayMode::Assist(session) => {
                let n = session.hits.len();
                if n == 0 {
                    return;
                }
                if vk == VK_RETURN.0 {
                    match session.hovered_idx {
                        Some(idx) if idx < n => self.commit_assist_selection(idx),
                        Some(_) => self.close_all_overlays(),
                        None => {}
                    }
                    return;
                }
                if (b'1' as u16..=b'6' as u16).contains(&vk) {
                    let idx = (vk - b'1' as u16) as usize;
                    if idx < n {
                        self.commit_assist_selection(idx);
                    }
                    return;
                }
                // Arrows cycle through the rows and the "Leave empty" button.
                let total = n + 1;
                let cur = session.hovered_idx.unwrap_or(0);
                let next = if vk == VK_DOWN.0 || vk == VK_RIGHT.0 {
                    (cur + 1) % total
                } else if vk == VK_UP.0 || vk == VK_LEFT.0 {
                    (cur + total - 1) % total
                } else {
                    return;
                };
                session.hover(Some(next));
                session.paint(self.hwnd_picker);
            }
            OverlayMode::Closed => {}
        }
    }

    fn on_drag_start(&mut self, hwnd_val: isize) {
        let top_max = !system_snap_enabled();
        if !(self.config.drag_snap_enabled || top_max) || !is_snappable_window(hwnd_val) {
            return;
        }
        // The user grabbed it: stop any glide still running on it.
        anim::stop_window(HWND(hwnd_val as *mut _));
        self.drag = Some(DragSession {
            hwnd: hwnd_val,
            active_overlay: false,
            last_render: None,
            hovered_zone: None,
            monitor: None,
            layout: None,
            top_max,
        });
        unsafe {
            let _ = SetTimer(Some(self.hwnd_ctrl), TIMER_DRAG_POLL, 16, None);
        }
    }

    fn on_drag_poll(&mut self) {
        if self.drag.is_none() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd_ctrl), TIMER_DRAG_POLL);
            }
            return;
        }

        // Safety fallback if MOVESIZEEND wasn't delivered
        if !is_key_down(VK_LBUTTON.0) {
            self.on_drag_end();
            return;
        }
        // Backup for pointer moves the hook doesn't see (e.g. SetCursorPos).
        self.on_carry_move();

        let shift_down = is_key_down(VK_SHIFT.0);
        let shift_ok = self.config.drag_snap_enabled && (!self.config.drag_snap_require_shift || shift_down);
        let (cx, cy) = cursor_pos();
        let Some(monitor) = monitor_from_point(cx, cy) else {
            return;
        };
        // Pointer on the top edge maximizes on drop, unless Shift asks for zones.
        let to_top = self.drag.as_ref().is_some_and(|d| d.top_max)
            && !(shift_down && self.config.drag_snap_enabled)
            && cy <= monitor.bounds.top + monitor.scale_px(DRAG_TOP_PX);

        if !shift_ok && !to_top {
            if let Some(drag) = self.drag.as_mut() {
                if drag.active_overlay {
                    drag.active_overlay = false;
                    drag.hovered_zone = None;
                    drag.last_render = None;
                    self.hide_zone_overlay();
                }
            }
            return;
        }

        let layout = if to_top {
            Layout {
                id: MAXIMIZE_ID.into(),
                name: "Maximize".into(),
                description: String::new(),
                zones: vec![NormZone::new(0.0, 0.0, 1.0, 1.0)],
            }
        } else {
            // The pointer at a screen edge or corner overrides the drag layout while it stays there.
            let edge = edge_layout_id(monitor.work_area, cx, cy, monitor.scale_px(DRAG_EDGE_PX))
                .and_then(|id| self.config.layouts.iter().find(|l| l.id == id).cloned());
            let Some(layout) = edge.or_else(|| self.drag_layout_for(&monitor)) else {
                return;
            };
            layout
        };
        let zones = compute_zone_rects(
            monitor.work_area,
            &layout,
            monitor.scale_px(self.config.outer_margin_px),
            monitor.scale_px(self.config.gap_px),
        );
        let hovered = if to_top { Some(0) } else { hit_test_zone(&zones, cx, cy, monitor.scale_px(self.config.gap_px)) };

        let key = DragRenderKey {
            hmonitor: monitor.hmonitor,
            hovered_zone: hovered,
            layout_id: layout.id.clone(),
        };

        let needs_paint = self
            .drag
            .as_ref()
            .map_or(false, |d| d.last_render.as_ref() != Some(&key));

        if needs_paint {
            self.show_zones(monitor.clone(), layout, hovered, true);
        }

        if let Some(drag) = self.drag.as_mut() {
            drag.active_overlay = true;
            drag.hovered_zone = hovered;
            drag.monitor = Some(monitor);
            drag.last_render = Some(key);
        }
    }

    /// The drag layout for `monitor`, chosen once per monitor per drag: in Auto it depends on how
    /// many windows are on that monitor, counting the one being dragged.
    fn drag_layout_for(&mut self, monitor: &MonitorInfo) -> Option<Layout> {
        let drag = self.drag.as_mut()?;
        if let Some((hm, l)) = &drag.layout {
            if *hm == monitor.hmonitor {
                return Some(l.clone());
            }
        }
        let count = if self.config.drag_snap_layout_id == AUTO_DRAG_LAYOUT {
            1 + enumerate_snappable_windows()
                .iter()
                .filter(|w| w.hwnd != drag.hwnd)
                .filter(|w| monitor_from_window(w.hwnd).is_some_and(|m| m.hmonitor == monitor.hmonitor))
                .count()
        } else {
            0
        };
        let layout = self.config.drag_layout(count)?.clone();
        drag.layout = Some((monitor.hmonitor, layout.clone()));
        Some(layout)
    }

    fn on_drag_end(&mut self) {
        self.end_carry();
        unsafe {
            let _ = KillTimer(Some(self.hwnd_ctrl), TIMER_DRAG_POLL);
        }
        let Some(drag) = self.drag.take() else {
            return;
        };
        if drag.active_overlay {
            self.hide_zone_overlay();
            if drag.last_render.as_ref().is_some_and(|k| k.layout_id == MAXIMIZE_ID) {
                if let Some(prev) = maximize_window(drag.hwnd) {
                    self.undo_stack.push((drag.hwnd, prev));
                }
                return;
            }
            if let (Some(zone_idx), Some(monitor)) = (drag.hovered_zone, drag.monitor) {
                // The layout last shown, which the edge override may have swapped in.
                let shown = drag.last_render.and_then(|k| self.config.layouts.iter().find(|l| l.id == k.layout_id).cloned());
                if let Some(layout) = shown {
                    let zones = compute_zone_rects(
                        monitor.work_area,
                        &layout,
                        monitor.scale_px(self.config.outer_margin_px),
                        monitor.scale_px(self.config.gap_px),
                    );
                    if let Some(rect) = zones.get(zone_idx).copied() {
                        self.snap_and_record(drag.hwnd, rect, false);
                    }
                }
            }
        }
    }

    /// With Windows snap off a maximized window can't be dragged at all, so we pull it down
    /// ourselves; the hook that spots the press is only needed (and only costs) then.
    fn sync_mouse_hook(&mut self) {
        let want = !system_snap_enabled();
        if want == self.mouse_hook.is_some() {
            return;
        }
        unsafe {
            match self.mouse_hook.take() {
                Some(h) => {
                    let _ = UnhookWindowsHookEx(h);
                }
                None => self.mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), None, 0).ok(),
            }
        }
    }

    /// A maximized window's title bar was pressed: watch for the drag that pulls it down.
    fn on_caption_press(&mut self, hwnd: isize, x: i32, y: i32) {
        self.press = Some((hwnd, x, y));
        unsafe {
            let _ = SetTimer(Some(self.hwnd_ctrl), TIMER_PRESS, 16, None);
        }
    }

    /// Once the pressed pointer moves past the system drag threshold, the window comes off.
    fn on_press_poll(&mut self) {
        let Some((hwnd, x, y)) = self.press else {
            return;
        };
        let (cx, cy) = cursor_pos();
        let held = is_key_down(VK_LBUTTON.0);
        let moved = unsafe { (cx - x).abs() > GetSystemMetrics(SM_CXDRAG) || (cy - y).abs() > GetSystemMetrics(SM_CYDRAG) };
        if held && !moved {
            return;
        }
        self.press = None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd_ctrl), TIMER_PRESS);
        }
        if !held {
            return;
        }
        if let Some((ox, oy)) = tear_off_maximized(hwnd, (x, y), (cx, cy)) {
            self.carry = Some((hwnd, ox, oy));
            CARRYING.store(true, Ordering::Relaxed);
            // No MOVESIZESTART for our own carry: start the drag session so zones and drag-to-top work.
            self.on_drag_start(hwnd);
        }
    }

    /// The pointer moved while carrying a pulled-down window: the window follows, until release.
    fn on_carry_move(&mut self) {
        let Some((hwnd, ox, oy)) = self.carry else {
            return;
        };
        if !is_key_down(VK_LBUTTON.0) {
            self.end_carry();
            return;
        }
        let (cx, cy) = cursor_pos();
        move_window_to(hwnd, cx - ox, cy - oy);
    }

    fn end_carry(&mut self) {
        self.carry = None;
        CARRYING.store(false, Ordering::Relaxed);
    }

    fn reload_config(&mut self) {
        self.config = load_or_create_config(&self.config_path);
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd_ctrl), HOTKEY_PICKER);
        }
        register_picker_hotkey(self.hwnd_ctrl, &self.config.hotkey);
    }

    fn save_current_config(&self) {
        let _ = save_config(&self.config_path, &self.config);
    }
}

fn register_picker_hotkey(hwnd: HWND, spec: &str) {
    let (mods, vk) = parse_hotkey(spec).unwrap_or((MOD_CONTROL.0 | MOD_ALT.0, b'Z' as u32));
    unsafe {
        let ok = RegisterHotKey(
            Some(hwnd),
            HOTKEY_PICKER,
            HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT.0),
            vk,
        );
        if ok.is_err() {
            // Fallback to Alt+Shift+Z if primary hotkey is occupied
            let _ = RegisterHotKey(
                Some(hwnd),
                HOTKEY_PICKER,
                HOT_KEY_MODIFIERS(MOD_ALT.0 | 0x4 | MOD_NOREPEAT.0),
                b'Z' as u32,
            );
        }
    }
}

/// Installed only while Windows snap is off. Low-level hooks must return fast: plain moves return
/// at once, and the title-bar check (a 50 ms-capped message to the app) runs only for presses on
/// a maximized window.
unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let msg = wparam.0 as u32;
    if code >= 0 && msg == WM_LBUTTONDOWN {
        let pt = (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt;
        // Checked here, before the press reaches the app (see maximized_caption_under).
        if let Some(h) = maximized_caption_under(pt.x, pt.y) {
            let pos = (((pt.y as u16 as u32) << 16) | (pt.x as u16 as u32)) as isize;
            let ctrl = HWND(CTRL_HWND.load(Ordering::Relaxed) as *mut _);
            let _ = PostMessageW(Some(ctrl), WM_CAPTION_PRESS, WPARAM(h as usize), LPARAM(pos));
        }
    } else if code >= 0 && msg == WM_MOUSEMOVE && CARRYING.load(Ordering::Relaxed) && !CARRY_QUEUED.swap(true, Ordering::Relaxed) {
        // One queued move at a time: the handler reads the latest cursor position anyway.
        let ctrl = HWND(CTRL_HWND.load(Ordering::Relaxed) as *mut _);
        let _ = PostMessageW(Some(ctrl), WM_CARRY_MOVE, WPARAM(0), LPARAM(0));
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != 0 || hwnd.0.is_null() {
        return;
    }
    let hwnd_val = hwnd.0 as isize;
    with_state(|st| match event {
        EVENT_SYSTEM_MOVESIZESTART => st.on_drag_start(hwnd_val),
        EVENT_SYSTEM_MOVESIZEEND => st.on_drag_end(),
        _ => {}
    });
}

static WM_TASKBAR_CREATED: LazyLock<u32> =
    LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });

unsafe extern "system" fn ctrl_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            with_state(|st| match id {
                HOTKEY_PICKER => {
                    if matches!(st.mode, OverlayMode::Closed) {
                        st.open_picker();
                    } else {
                        st.close_all_overlays();
                    }
                }
                HOTKEY_UNDO => st.undo_last_snap(),
                HOTKEY_SNAP_LEFT => st.quick_snap_half(true),
                HOTKEY_SNAP_RIGHT => st.quick_snap_half(false),
                _ => {}
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_DRAG_POLL {
                with_state(|st| st.on_drag_poll());
            } else if wparam.0 == TIMER_PRESS {
                with_state(|st| st.on_press_poll());
            } else if wparam.0 == TIMER_FIT {
                with_state(|st| st.on_fit_timer());
            } else if wparam.0 == TIMER_HOVER_POLL {
                let (cx, cy) = cursor_pos();
                // Hit-test outside the state borrow: SendMessageTimeout dispatches incoming sent
                // messages (e.g. win-event callbacks) that would otherwise be dropped on re-entry.
                let needed = with_state(|st| st.hover_needs_hit_test()).unwrap_or(false);
                let hit = if needed { max_button_under_cursor(cx, cy) } else { None };
                with_state(|st| st.on_hover_poll(cx, cy, hit));
            }
            LRESULT(0)
        }
        WM_CAPTION_PRESS => {
            let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            with_state(|st| st.on_caption_press(wparam.0 as isize, x, y));
            LRESULT(0)
        }
        WM_CARRY_MOVE => {
            CARRY_QUEUED.store(false, Ordering::Relaxed);
            with_state(|st| st.on_carry_move());
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            if is_tray_left_click(lparam.0) {
                with_state(|st| st.open_picker());
            } else if is_tray_right_click(lparam.0) {
                with_state(|st| show_tray_menu(hwnd, &st.config, !st.undo_stack.is_empty()));
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            with_state(|st| match cmd {
                IDM_OPEN_PICKER => st.open_picker(),
                IDM_UNDO_SNAP => st.undo_last_snap(),
                IDM_TOGGLE_DRAG => {
                    st.config.drag_snap_enabled = !st.config.drag_snap_enabled;
                    st.save_current_config();
                }
                IDM_TOGGLE_HOVER => {
                    st.config.hover_maximize_enabled = !st.config.hover_maximize_enabled;
                    st.save_current_config();
                }
                IDM_TOGGLE_ASSIST => {
                    st.config.snap_assist_enabled = !st.config.snap_assist_enabled;
                    st.save_current_config();
                }
                IDM_OPEN_CONFIG => open_config_in_editor(&st.config_path),
                IDM_RELOAD_CONFIG => st.reload_config(),
                IDM_TOGGLE_WIN_SNAP => {
                    let on = !system_snap_enabled();
                    set_system_snap(on);
                    st.config.windows_snap_turned_off = !on;
                    st.sync_mouse_hook();
                    st.save_current_config();
                }
                IDM_DRAG_AUTO => {
                    st.config.drag_snap_layout_id = AUTO_DRAG_LAYOUT.to_string();
                    st.save_current_config();
                }
                IDM_EXIT => {
                    PostQuitMessage(0);
                }
                id if id >= IDM_LAYOUT_BASE => {
                    let idx = id - IDM_LAYOUT_BASE;
                    if let Some(layout) = st.config.layouts.get(idx) {
                        st.config.drag_snap_layout_id = layout.id.clone();
                        st.save_current_config();
                    }
                }
                _ => {}
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        m if m == *WM_TASKBAR_CREATED => {
            // Fails harmlessly if the icon is still there (also broadcast on DPI changes).
            let _ = add_tray_icon(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn picker_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            with_state(|st| st.handle_picker_mouse_move(x, y));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            with_state(|st| st.handle_picker_click(x, y));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            with_state(|st| st.handle_picker_keydown(wparam.0 as u16));
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 as u32 & 0xFFFF) == WA_INACTIVE {
                // No-op when re-entered from our own Show/SetForeground calls (with_state -> None).
                with_state(|st| st.close_all_overlays());
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn zone_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn run_application() -> Result<(), String> {
    let _gdiplus = GdiPlusGuard::init()?;

    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW failed: {e}"))?;

        let ctrl_cls = WNDCLASSW {
            lpfnWndProc: Some(ctrl_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("WinControlCtrl"),
            ..Default::default()
        };
        RegisterClassW(&ctrl_cls);

        let zone_cls = WNDCLASSW {
            lpfnWndProc: Some(zone_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("WinControlZoneOverlay"),
            ..Default::default()
        };
        RegisterClassW(&zone_cls);

        let picker_cls = WNDCLASSW {
            lpfnWndProc: Some(picker_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("WinControlPicker"),
            ..Default::default()
        };
        RegisterClassW(&picker_cls);

        let hwnd_ctrl = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("WinControlCtrl"),
            w!("WinControl"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW ctrl failed: {e}"))?;

        let hwnd_zone = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("WinControlZoneOverlay"),
            w!("WinControl Zones"),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            100,
            100,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW zone failed: {e}"))?;

        let hwnd_blur = acrylic::create()?;

        let hwnd_picker = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("WinControlPicker"),
            w!("WinControl Snap Layouts"),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            100,
            100,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW picker failed: {e}"))?;

        let config_path = config_file_path();
        let config = load_or_create_config(&config_path);

        register_picker_hotkey(hwnd_ctrl, &config.hotkey);
        let _ = RegisterHotKey(
            Some(hwnd_ctrl),
            HOTKEY_UNDO,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            b'U' as u32,
        );
        let _ = RegisterHotKey(
            Some(hwnd_ctrl),
            HOTKEY_SNAP_LEFT,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            VK_LEFT.0 as u32,
        );
        let _ = RegisterHotKey(
            Some(hwnd_ctrl),
            HOTKEY_SNAP_RIGHT,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            VK_RIGHT.0 as u32,
        );

        // Lets the broadcast through from non-elevated Explorer when we run as administrator.
        let _ = ChangeWindowMessageFilterEx(hwnd_ctrl, *WM_TASKBAR_CREATED, MSGFLT_ALLOW, None);
        let _tray = TrayIcon::create(hwnd_ctrl)?;

        let hook = SetWinEventHook(
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        APP_STATE.with(|cell| {
            *cell.borrow_mut() = Some(AppState {
                config_path,
                config,
                hwnd_ctrl,
                hwnd_zone,
                hwnd_blur,
                hwnd_picker,
                drag: None,
                zone: None,
                mode: OverlayMode::Closed,
                undo_stack: Vec::new(),
                snapped: Vec::new(),
                fit_pending: Vec::new(),
                hover: None,
                hover_left_at: None,
                press: None,
                carry: None,
                mouse_hook: None,
            });
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.sync_mouse_hook();
            }
        });
        let _ = SetTimer(Some(hwnd_ctrl), TIMER_HOVER_POLL, 50, None);
        CTRL_HWND.store(hwnd_ctrl.0 as isize, Ordering::Relaxed);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook.0.is_null() {
            let _ = UnhookWinEvent(hook);
        }
        let _ = UnregisterHotKey(Some(hwnd_ctrl), HOTKEY_PICKER);
        let _ = UnregisterHotKey(Some(hwnd_ctrl), HOTKEY_UNDO);
        let _ = UnregisterHotKey(Some(hwnd_ctrl), HOTKEY_SNAP_LEFT);
        let _ = UnregisterHotKey(Some(hwnd_ctrl), HOTKEY_SNAP_RIGHT);

        APP_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
        let _ = DestroyWindow(hwnd_picker);
        let _ = DestroyWindow(hwnd_blur);
        let _ = DestroyWindow(hwnd_zone);
        let _ = DestroyWindow(hwnd_ctrl);
        let _ = PCWSTR::null();
    }

    Ok(())
}
