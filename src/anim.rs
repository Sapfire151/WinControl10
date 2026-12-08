//! Spring motion for every transition: hover highlights morph between items, panels fade and
//! slide in/out, snapped windows glide into their zone. One frame clock paced by DWM composition
//! (the display's refresh rate) drives it all and pauses once everything is at rest. Honors Windows' "Show animations in Windows" (reduced motion).

use crate::layout::RectI32;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetWindowRect, IsWindowVisible, PostMessageW, RegisterClassW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, UpdateLayeredWindow, HWND_MESSAGE,
    SPI_GETCLIENTAREAANIMATION, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WNDCLASSW,
};

/// (stiffness, damping). Damping ratio ≈0.8: quick, with a hint of overshoot.
const SNAPPY: (f32, f32) = (520.0, 36.0);
/// ≈0.7: panels bounce a little past their resting spot as they arrive.
const POP: (f32, f32) = (340.0, 26.0);
/// ≈0.95: real windows glide without visibly overshooting the zone edge.
const GLIDE: (f32, f32) = (300.0, 33.0);

thread_local! {
    static MOTION: Cell<bool> = const { Cell::new(true) };
    static FRAME_HWND: Cell<Option<HWND>> = const { Cell::new(None) };
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    static PANELS: RefCell<Vec<Presence>> = const { RefCell::new(Vec::new()) };
    static WINDOWS: RefCell<Vec<(HWND, SpringRect)>> = const { RefCell::new(Vec::new()) };
}

// ─── Springs ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pos: f32,
    vel: f32,
    target: f32,
}

impl Spring {
    fn new(v: f32) -> Self {
        Self { pos: v, vel: 0.0, target: v }
    }

    fn at_rest(&self) -> bool {
        self.pos == self.target && self.vel == 0.0
    }

    /// Advances `dt` seconds. False when it was already at rest (nothing to redraw).
    fn step(&mut self, dt: f32, (k, c): (f32, f32), eps: f32) -> bool {
        if self.at_rest() {
            return false;
        }
        if !MOTION.get() {
            *self = Self::new(self.target);
            return true;
        }
        const SUB: u32 = 4; // semi-implicit Euler sub-steps keep stiff springs stable at 30 fps
        let h = dt / SUB as f32;
        for _ in 0..SUB {
            self.vel += (-k * (self.pos - self.target) - c * self.vel) * h;
            self.pos += self.vel * h;
        }
        if (self.pos - self.target).abs() < eps && self.vel.abs() < eps * 20.0 {
            *self = Self::new(self.target);
        }
        true
    }
}

fn edges(r: RectI32) -> [f32; 4] {
    [r.left as f32, r.top as f32, r.right as f32, r.bottom as f32]
}

/// A rectangle whose four edges spring independently: position and size morph together.
#[derive(Debug, Clone, Copy)]
pub struct SpringRect([Spring; 4]);

impl SpringRect {
    fn new(r: RectI32) -> Self {
        Self(edges(r).map(Spring::new))
    }

    fn set(&mut self, r: RectI32) {
        for (s, v) in self.0.iter_mut().zip(edges(r)) {
            s.target = v;
        }
    }

    fn step(&mut self, dt: f32, cfg: (f32, f32)) -> bool {
        self.0.iter_mut().fold(false, |moved, s| s.step(dt, cfg, 0.5) | moved)
    }

    fn at_rest(&self) -> bool {
        self.0.iter().all(Spring::at_rest)
    }

    fn rect(&self) -> RectI32 {
        let [l, t, r, b] = self.0.map(|s| s.pos.round() as i32);
        RectI32::new(l, t, r, b)
    }

    fn target(&self) -> RectI32 {
        let [l, t, r, b] = self.0.map(|s| s.target.round() as i32);
        RectI32::new(l, t, r, b)
    }
}

/// Hover highlight: morphs from item to item, and pops in from 80% when it first appears.
#[derive(Debug, Default)]
pub struct Highlight(Option<SpringRect>);

impl Highlight {
    pub fn to(&mut self, target: Option<RectI32>) {
        self.0 = target.map(|t| {
            let (dx, dy) = (t.width() / 10, t.height() / 10);
            let mut r = self.0.unwrap_or_else(|| {
                SpringRect::new(RectI32::new(t.left + dx, t.top + dy, t.right - dx, t.bottom - dy))
            });
            r.set(t);
            r
        });
        kick();
    }

    /// True when it moved this frame and its owner must repaint.
    pub fn step(&mut self, dt: f32) -> bool {
        self.0.as_mut().is_some_and(|r| r.step(dt, SNAPPY))
    }

    pub fn rect(&self) -> Option<RectI32> {
        self.0.map(|r| r.rect())
    }
}

// ─── Panel presence (fade + slide of our layered windows) ───────────────────

struct Presence {
    hwnd: HWND,
    p: Spring,
    /// Resting top-left, as last passed to `present`.
    base: (i32, i32),
    /// Device px the panel rises by while it springs in.
    slide: i32,
}

impl Presence {
    fn frame(&self) -> (i32, i32, u8) {
        let p = self.p.pos;
        let dy = ((1.0 - p) * self.slide as f32).round() as i32;
        (self.base.0, self.base.1 + dy, (p.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

fn top_left(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut rc);
    }
    (rc.left, rc.top)
}

/// Springs `hwnd` in (call before painting it). Hidden, or hidden-and-reshown in the same message
/// (a content swap), it enters fresh from 0; caught mid-fade-out, it turns around from there.
pub fn show(hwnd: HWND, slide: i32) {
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    PANELS.with_borrow_mut(|v| match v.iter_mut().find(|e| e.hwnd == hwnd) {
        Some(e) => {
            if !visible || (e.p.target == 0.0 && e.p.pos >= 1.0) {
                e.p = Spring::new(0.0);
            }
            e.p.target = 1.0;
            e.slide = slide;
        }
        None => v.push(Presence {
            hwnd,
            p: Spring { target: 1.0, ..Spring::new(if visible { 1.0 } else { 0.0 }) },
            base: top_left(hwnd),
            slide,
        }),
    });
    kick();
}

/// Springs `hwnd` out, then hides it.
pub fn hide(hwnd: HWND) {
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return;
    }
    PANELS.with_borrow_mut(|v| match v.iter_mut().find(|e| e.hwnd == hwnd) {
        Some(e) => e.p.target = 0.0,
        None => v.push(Presence { hwnd, p: Spring { target: 0.0, ..Spring::new(1.0) }, base: top_left(hwnd), slide: 0 }),
    });
    kick();
}

/// Where `present` should put `hwnd` (asked for top-left `x, y`) and at what opacity.
pub fn placement(hwnd: HWND, x: i32, y: i32) -> (i32, i32, u8) {
    PANELS.with_borrow_mut(|v| match v.iter_mut().find(|e| e.hwnd == hwnd) {
        Some(e) => {
            e.base = (x, y);
            e.frame()
        }
        None => (x, y, 255),
    })
}

fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
    }
}

fn tick_panels(dt: f32) -> bool {
    let frames: Vec<_> = PANELS.with_borrow_mut(|v| {
        v.iter_mut()
            .filter_map(|e| {
                let gone = e.p.target == 0.0;
                e.p.step(dt, POP, 0.002).then(|| (e.hwnd, e.frame(), gone && e.p.at_rest()))
            })
            .collect()
    });
    // Applied outside the borrow: hiding can send WM_ACTIVATE, whose handlers call `hide`.
    for &(hwnd, (x, y, a), gone) in &frames {
        unsafe {
            if gone {
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else {
                // No source DC: moves the window and changes its opacity without repainting.
                let _ = UpdateLayeredWindow(hwnd, None, Some(&POINT { x, y }), None, None, None, COLORREF(0), Some(&blend(a)), ULW_ALPHA);
            }
        }
    }
    !frames.is_empty()
}

// ─── Real windows gliding into place ─────────────────────────────────────────

/// Glides another app's window from outer rect `from` to `to`; retargets if it is already moving.
pub fn move_window(hwnd: HWND, from: RectI32, to: RectI32) {
    // On battery the window jumps: every glide frame makes the other app re-layout and repaint.
    if !motion_enabled() || on_battery() {
        set_window(hwnd, to);
        return;
    }
    WINDOWS.with_borrow_mut(|v| match v.iter_mut().find(|(h, _)| *h == hwnd) {
        Some((_, r)) => r.set(to),
        None => {
            let mut r = SpringRect::new(from);
            r.set(to);
            v.push((hwnd, r));
        }
    });
    kick();
}

/// Where a gliding window will come to rest.
pub fn window_target(hwnd: HWND) -> Option<RectI32> {
    WINDOWS.with_borrow(|v| v.iter().find(|(h, _)| *h == hwnd).map(|(_, r)| r.target()))
}

/// Lets go of a window (the user grabbed it).
pub fn stop_window(hwnd: HWND) {
    WINDOWS.with_borrow_mut(|v| v.retain(|(h, _)| *h != hwnd));
}

fn set_window(hwnd: HWND, r: RectI32) {
    unsafe {
        // Async: a slow or hung app must not stall our UI thread mid-animation.
        let _ = SetWindowPos(hwnd, None, r.left, r.top, r.width(), r.height(), SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

fn tick_windows(dt: f32) -> bool {
    let frames: Vec<_> = WINDOWS.with_borrow_mut(|v| {
        let f = v.iter_mut().filter_map(|(h, r)| r.step(dt, GLIDE).then(|| (*h, r.rect()))).collect();
        v.retain(|(_, r)| !r.at_rest());
        f
    });
    for &(h, r) in &frames {
        set_window(h, r);
    }
    !frames.is_empty()
}

// ─── Frame clock ─────────────────────────────────────────────────────────────

fn motion_enabled() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    on.as_bool()
}

/// Unplugged, or battery saver on.
fn on_battery() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && (s.ACLineStatus == 0 || s.SystemStatusFlag == 1)
}

const WM_FRAME: u32 = WM_APP + 0x40;
/// On battery the clock caps itself near 60 fps (120/144 Hz laptop panels would double the repaints).
static BATTERY: AtomicBool = AtomicBool::new(false);
/// The clock thread should keep ticking.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// A WM_FRAME is queued or being handled: post no other until it is done.
static PENDING: AtomicBool = AtomicBool::new(false);
static CLOCK: OnceLock<std::thread::Thread> = OnceLock::new();

/// Makes sure the frame clock runs; it pauses itself when everything is at rest.
pub fn kick() {
    MOTION.set(motion_enabled());
    BATTERY.store(on_battery(), SeqCst);
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    LAST.set(Some(Instant::now()));
    let Some(hwnd) = frame_window() else {
        // No clock window (should not happen): jump everything to its end state instead of freezing.
        MOTION.set(false);
        RUNNING.store(false, SeqCst);
        on_frame();
        return;
    };
    let target = hwnd.0 as isize;
    CLOCK.get_or_init(|| std::thread::spawn(move || clock_loop(target)).thread().clone()).unpark();
}

/// Posts one WM_FRAME per DWM composition. SetTimer can't do this: it rounds 16 ms up to two
/// 15.6 ms system ticks (32 fps) and never matches 120/144 Hz displays.
fn clock_loop(target: isize) {
    let mut last_post = Instant::now();
    loop {
        while !RUNNING.load(SeqCst) {
            std::thread::park();
        }
        let t = Instant::now();
        // Blocks until the next composition; returns at once when DWM is idle (locked, display off).
        if unsafe { DwmFlush() }.is_err() || t.elapsed() < Duration::from_millis(1) {
            std::thread::sleep(Duration::from_millis(4));
        }
        if BATTERY.load(SeqCst) && last_post.elapsed() < Duration::from_millis(15) {
            continue;
        }
        last_post = Instant::now();
        if !PENDING.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(HWND(target as _)), WM_FRAME, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Message-only window on the UI thread that receives the clock's WM_FRAME.
fn frame_window() -> Option<HWND> {
    if let Some(h) = FRAME_HWND.get() {
        return Some(h);
    }
    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        let cls = WNDCLASSW { lpfnWndProc: Some(frame_proc), hInstance: hinstance.into(), lpszClassName: w!("WinControlFrameClock"), ..Default::default() };
        RegisterClassW(&cls);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("WinControlFrameClock"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinstance.into()), None).ok()?;
        FRAME_HWND.set(Some(h));
        Some(h)
    }
}

unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != WM_FRAME {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    on_frame();
    // Cleared after painting, so a slow frame lets queued input through before the next one.
    PENDING.store(false, SeqCst);
    LRESULT(0)
}

fn on_frame() {
    let now = Instant::now();
    let dt = LAST
        .replace(Some(now))
        .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32())
        .min(1.0 / 30.0);
    let busy = tick_panels(dt) | tick_windows(dt) | crate::app::tick_animations(dt) | crate::tray::tick_animations(dt);
    if !busy {
        RUNNING.store(false, SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Spring, cfg: (f32, f32), eps: f32) -> (usize, f32) {
        let (mut frames, mut peak) = (0, s.pos);
        while s.step(1.0 / 60.0, cfg, eps) {
            frames += 1;
            peak = peak.max(s.pos);
            assert!(frames < 120, "spring never settled");
        }
        (frames, peak)
    }

    #[test]
    fn springs_settle_exactly_on_target() {
        for cfg in [SNAPPY, POP, GLIDE] {
            let mut s = Spring { target: 300.0, ..Spring::new(0.0) };
            let (frames, _) = run(&mut s, cfg, 0.5);
            assert_eq!(s.pos, 300.0);
            assert!(frames < 60, "{cfg:?} took {frames} frames");
        }
    }

    #[test]
    fn panels_overshoot_windows_barely_do() {
        let mut pop = Spring { target: 1.0, ..Spring::new(0.0) };
        assert!(run(&mut pop, POP, 0.002).1 > 1.02);
        let mut glide = Spring { target: 100.0, ..Spring::new(0.0) };
        assert!(run(&mut glide, GLIDE, 0.5).1 < 100.5);
    }

    #[test]
    fn highlight_pops_in_then_morphs() {
        let mut h = Highlight::default();
        let a = RectI32::new(0, 0, 100, 40);
        h.to(Some(a));
        assert_ne!(h.rect(), Some(a), "first appearance starts shrunk");
        while h.step(1.0 / 60.0) {}
        assert_eq!(h.rect(), Some(a));
        let b = RectI32::new(0, 50, 100, 90);
        h.to(Some(b));
        h.step(1.0 / 60.0);
        let mid = h.rect().unwrap();
        assert!(mid.top > 0 && mid.top < 50, "morphs from a toward b");
        h.to(None);
        assert_eq!(h.rect(), None);
    }
}
