use crate::layout::RectI32;
use std::mem::size_of;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};

const MONITORINFOF_PRIMARY: u32 = 1;

#[derive(Debug, Clone)]
pub struct MonitorInfo {
    pub hmonitor: isize,
    pub name: String,
    pub bounds: RectI32,
    pub work_area: RectI32,
    pub dpi_scale: f32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn scale_px(&self, logical_px: i32) -> i32 {
        ((logical_px as f32) * self.dpi_scale).round() as i32
    }
}

pub fn enable_per_monitor_dpi() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn read_monitor_info(hmonitor: HMONITOR) -> Option<MonitorInfo> {
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmonitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
            return None;
        }
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let dpi_scale = (dpi_x as f32 / 96.0).max(1.0);

        let name_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..name_len]);

        let rc = info.monitorInfo.rcMonitor;
        let wa = info.monitorInfo.rcWork;

        Some(MonitorInfo {
            hmonitor: hmonitor.0 as isize,
            name,
            bounds: RectI32::new(rc.left, rc.top, rc.right, rc.bottom),
            work_area: RectI32::new(wa.left, wa.top, wa.right, wa.bottom),
            dpi_scale,
            is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
        })
    }
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
    if let Some(m) = read_monitor_info(hmonitor) {
        list.push(m);
    }
    BOOL(1)
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }
    monitors
}

pub fn monitor_from_point(x: i32, y: i32) -> Option<MonitorInfo> {
    unsafe {
        let hm = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if hm.0.is_null() {
            None
        } else {
            read_monitor_info(hm)
        }
    }
}

pub fn monitor_from_window(hwnd_val: isize) -> Option<MonitorInfo> {
    unsafe {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hm.0.is_null() {
            None
        } else {
            read_monitor_info(hm)
        }
    }
}
