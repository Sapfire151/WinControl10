//! GDI+ painting for every surface. Visual spec: DESIGN.md (Windows-native Fluent look,
//! colours from `theme::current()`, all px values scaled by the monitor's DPI).

use crate::layout::{compute_thumbnail_rects, compute_zone_rects, Layout, NormZone, RectI32};
use crate::monitor::MonitorInfo;
use crate::theme::{self, Palette};
use crate::window_mgr::{get_window_icon, WindowEntry};
use std::mem::size_of;
use std::ptr::null_mut;
use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW,
    ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, FontStyleBold, FontStyleRegular, GdipAddPathArc, GdipCloneStringFormat,
    GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateFont, GdipCreateFontFamilyFromName,
    GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
    GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen,
    GdipDeleteStringFormat, GdipDisposeImage, GdipDrawArc, GdipDrawImageRectI, GdipDrawLine,
    GdipDrawLines, GdipDrawPath, GdipDrawString, GdipFillPath, GdipGraphicsClear,
    GdipMeasureString, GdipSetInterpolationMode, GdipSetPixelOffsetMode, GdipSetSmoothingMode,
    GdipSetStringFormatAlign, GdipSetStringFormatFlags, GdipSetStringFormatLineAlign,
    GdipSetStringFormatTrimming, GdipSetTextRenderingHint, GdipStringFormatGetGenericTypographic,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBitmap, GpBrush, GpFont,
    GpFontFamily, GpGraphics, GpImage, GpPath, GpPen, GpSolidFill, GpStringFormat, PointF, RectF,
    InterpolationModeHighQualityBicubic, PixelOffsetModeHalf, SmoothingModeAntiAlias,
    StringAlignment, StringAlignmentCenter, StringAlignmentFar, StringAlignmentNear,
    StringTrimmingEllipsisCharacter, TextRenderingHintClearTypeGridFit, Unit,
};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, UpdateLayeredWindow, HICON, ICONINFO, ULW_ALPHA};

const UNIT_PIXEL: Unit = Unit(2i32);
const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

/// Transparent margin around floating surfaces that holds the painted drop shadow (logical px).
const SHADOW_MARGIN: f32 = 24.0;
/// (y offset, blur, alpha) layers, DESIGN.md "Shadow Vocabulary".
const SHADOW_FLYOUT: &[(f32, f32, f32)] = &[(8.0, 24.0, 0.20), (2.0, 6.0, 0.10)];
const SHADOW_PICKER: &[(f32, f32, f32)] = &[(8.0, 24.0, 0.18), (2.0, 6.0, 0.10)];
const SHADOW_MENU: &[(f32, f32, f32)] = &[(8.0, 24.0, 0.22), (2.0, 6.0, 0.12)];
const SHADOW_PILL: &[(f32, f32, f32)] = &[(8.0, 24.0, 0.20)];

// Drag overlay zones sit on arbitrary wallpaper, so they are theme-independent.
const OVERLAY_ZONE_FILL: u32 = 0x29808080;
const OVERLAY_ZONE_STROKE: u32 = 0xB3FFFFFF;
const OVERLAY_ZONE_RING: u32 = 0x80000000;

/// Returns true when `s` contains at least one Thai Unicode code point (U+0E00–U+0E7F).
fn contains_thai(s: &str) -> bool {
    s.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c))
}

/// Logical px -> device px for `monitor`.
fn px(monitor: &MonitorInfo, v: f32) -> i32 {
    (v * monitor.dpi_scale).round() as i32
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

// ─── GDI+ guard ──────────────────────────────────────────────────────────────

pub struct GdiPlusGuard {
    token: usize,
}

impl GdiPlusGuard {
    pub fn init() -> Result<Self, String> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: false.into(),
            SuppressExternalCodecs: false.into(),
        };
        let mut token = 0usize;
        let status = unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
        if status.0 != 0 {
            return Err(format!("GdiplusStartup failed with status {}", status.0));
        }
        Ok(Self { token })
    }
}

impl Drop for GdiPlusGuard {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.token);
        }
    }
}

/// Attempts to resolve a font family by trying each name in order; null if none exists.
unsafe fn resolve_font_family(candidates: &[&str]) -> *mut GpFontFamily {
    for name in candidates {
        let mut ff: *mut GpFontFamily = null_mut();
        let hname = HSTRING::from(*name);
        let st = GdipCreateFontFamilyFromName(windows::core::PCWSTR(hname.as_ptr()), null_mut(), &mut ff);
        if st.0 == 0 && !ff.is_null() {
            return ff;
        }
    }
    null_mut()
}

// ─── Layered canvas ──────────────────────────────────────────────────────────

/// ARGB 32-bit DIB surface painted with GDI+ and presented via `UpdateLayeredWindow`.
pub struct LayeredCanvas {
    hdc_screen: HDC,
    hdc_mem: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    graphics: *mut GpGraphics,
    font_family_latin: *mut GpFontFamily,
    /// "Segoe UI Semibold" (weight 600); null falls back to Segoe UI bold.
    font_family_semibold: *mut GpFontFamily,
    font_family_thai: *mut GpFontFamily,
    width: i32,
    height: i32,
}

thread_local! {
    /// Canvases of recently painted sizes, reused by the next frame (see Drop).
    static SPARE: std::cell::RefCell<Vec<std::mem::ManuallyDrop<LayeredCanvas>>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl LayeredCanvas {
    pub fn new(width: i32, height: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let spare = SPARE.with_borrow_mut(|v| v.iter().position(|c| c.width == w && c.height == h).map(|i| v.swap_remove(i)));
        if let Some(c) = spare {
            return Ok(std::mem::ManuallyDrop::into_inner(c)); // every painter clears it first
        }
        unsafe {
            let hdc_screen = GetDC(None);
            let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = null_mut();
            let hbmp = CreateDIBSection(Some(hdc_mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
            let old_obj = SelectObject(hdc_mem, HGDIOBJ(hbmp.0));

            let mut graphics: *mut GpGraphics = null_mut();
            let st = GdipCreateFromHDC(hdc_mem, &mut graphics);
            if st.0 != 0 || graphics.is_null() {
                let _ = SelectObject(hdc_mem, old_obj);
                let _ = DeleteObject(HGDIOBJ(hbmp.0));
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(None, hdc_screen);
                return Err(format!("GdipCreateFromHDC failed: {}", st.0));
            }
            let _ = GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            // Pixel i covers [i, i+1]: integer rects fill crisply, half-offset 1px lines are sharp.
            let _ = GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
            // ClearType matches the rest of Windows; grayscale AA looked jagged. Safe because all text sits on opaque panels.
            let _ = GdipSetTextRenderingHint(graphics, TextRenderingHintClearTypeGridFit);
            let _ = GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);

            Ok(Self {
                hdc_screen,
                hdc_mem,
                hbmp,
                old_obj,
                graphics,
                font_family_latin: resolve_font_family(&["Segoe UI", "Tahoma", "Arial"]),
                font_family_semibold: resolve_font_family(&["Segoe UI Semibold"]),
                font_family_thai: resolve_font_family(&["Leelawadee UI", "Leelawadee", "Tahoma"]),
                width: w,
                height: h,
            })
        }
    }

    pub fn clear(&self, argb: u32) {
        unsafe {
            let _ = GdipGraphicsClear(self.graphics, argb);
        }
    }

    unsafe fn make_round_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut GpPath {
        let mut path: *mut GpPath = null_mut();
        let _ = GdipCreatePath(FillModeAlternate, &mut path);
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.5);
        let d = r * 2.0;
        let _ = GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        let _ = GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        let _ = GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        let _ = GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        let _ = GdipClosePathFigure(path);
        path
    }

    unsafe fn fill_path(&self, path: *mut GpPath, color: u32) {
        let mut brush: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(color, &mut brush).0 == 0 && !brush.is_null() {
            let _ = GdipFillPath(self.graphics, brush as *mut GpBrush, path);
            let _ = GdipDeleteBrush(brush as *mut GpBrush);
        }
    }

    unsafe fn with_pen(&self, color: u32, width: f32, f: impl FnOnce(*mut GpPen)) {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen).0 == 0 && !pen.is_null() {
            f(pen);
            let _ = GdipDeletePen(pen);
        }
    }

    /// Fills `rect` and/or strokes it inside its edge (the stroke never grows the shape).
    pub fn draw_round_rect(
        &self,
        rect: RectI32,
        radius: f32,
        fill_argb: Option<u32>,
        stroke_argb: Option<(u32, f32)>,
    ) {
        let (x, y) = (rect.left as f32, rect.top as f32);
        let (w, h) = (rect.width() as f32, rect.height() as f32);
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        unsafe {
            if let Some(color) = fill_argb {
                let path = Self::make_round_rect_path(x, y, w, h, radius);
                if !path.is_null() {
                    self.fill_path(path, color);
                    let _ = GdipDeletePath(path);
                }
            }
            if let Some((color, width)) = stroke_argb {
                let i = width * 0.5;
                let path = Self::make_round_rect_path(x + i, y + i, w - width, h - width, (radius - i).max(0.5));
                if !path.is_null() {
                    self.with_pen(color, width, |pen| {
                        let _ = GdipDrawPath(self.graphics, pen, path);
                    });
                    let _ = GdipDeletePath(path);
                }
            }
        }
    }

    /// Soft drop shadow under `rect`: stacked translucent round rects approximating a blur.
    pub fn draw_shadow(&self, rect: RectI32, radius: f32, scale: f32, layers: &[(f32, f32, f32)]) {
        const STEPS: usize = 8;
        for &(dy, blur, alpha) in layers {
            let spread = blur * 0.6 * scale;
            let a = ((alpha / STEPS as f32) * 255.0).round().max(1.0) as u32;
            for i in 0..STEPS {
                let e = spread * (1.0 - i as f32 / STEPS as f32);
                unsafe {
                    let path = Self::make_round_rect_path(
                        rect.left as f32 - e,
                        rect.top as f32 - e + dy * scale,
                        rect.width() as f32 + 2.0 * e,
                        rect.height() as f32 + 2.0 * e,
                        radius + e,
                    );
                    if !path.is_null() {
                        self.fill_path(path, a << 24);
                        let _ = GdipDeletePath(path);
                    }
                }
            }
        }
    }

    /// 1px-wide horizontal line covering pixel row `y`.
    pub fn draw_hline(&self, x0: i32, x1: i32, y: i32, color_argb: u32, width: f32) {
        unsafe {
            self.with_pen(color_argb, width, |pen| {
                let yf = y as f32 + width * 0.5;
                let _ = GdipDrawLine(self.graphics, pen, x0 as f32, yf, x1 as f32, yf);
            });
        }
    }

    /// Polyline through `points` (already in canvas coordinates).
    pub fn draw_lines(&self, points: &[(f32, f32)], color: u32, width: f32) {
        let pts: Vec<PointF> = points.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        unsafe {
            self.with_pen(color, width, |pen| {
                let _ = GdipDrawLines(self.graphics, pen, pts.as_ptr(), pts.len() as i32);
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_arc(&self, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32, color: u32, width: f32) {
        unsafe {
            self.with_pen(color, width, |pen| {
                let _ = GdipDrawArc(self.graphics, pen, x, y, w, h, start, sweep);
            });
        }
    }

    /// Creates the font for `text`: Leelawadee UI for Thai, Segoe UI otherwise; `strong` = weight 600.
    unsafe fn make_font(&self, text: &str, size_px: f32, strong: bool) -> *mut GpFont {
        let (family, style) = if contains_thai(text) && !self.font_family_thai.is_null() {
            (self.font_family_thai, if strong { FontStyleBold.0 } else { FontStyleRegular.0 })
        } else if strong && !self.font_family_semibold.is_null() {
            (self.font_family_semibold, FontStyleRegular.0)
        } else {
            (self.font_family_latin, if strong { FontStyleBold.0 } else { FontStyleRegular.0 })
        };
        let mut font: *mut GpFont = null_mut();
        if family.is_null() || GdipCreateFont(family, size_px, style, UNIT_PIXEL, &mut font).0 != 0 {
            return null_mut();
        }
        font
    }

    /// Single-line typographic format (no GDI+ side padding), ellipsis trimming.
    unsafe fn make_format(align: StringAlignment) -> *mut GpStringFormat {
        let mut generic: *mut GpStringFormat = null_mut();
        let mut format: *mut GpStringFormat = null_mut();
        // The generic format is a GDI+-owned static: clone it, never delete it.
        if GdipStringFormatGetGenericTypographic(&mut generic).0 != 0
            || GdipCloneStringFormat(generic, &mut format).0 != 0
            || format.is_null()
        {
            return null_mut();
        }
        const NO_WRAP: i32 = 0x1000;
        const LINE_LIMIT: i32 = 0x2000;
        let _ = GdipSetStringFormatFlags(format, NO_WRAP | LINE_LIMIT);
        let _ = GdipSetStringFormatAlign(format, align);
        let _ = GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
        let _ = GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
        format
    }

    /// Advance width of `text` in device px.
    pub fn measure_text(&self, text: &str, size_px: f32, strong: bool) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        unsafe {
            let font = self.make_font(text, size_px, strong);
            if font.is_null() {
                return 0.0;
            }
            let format = Self::make_format(StringAlignmentNear);
            let hstr = HSTRING::from(text);
            let layout = RectF { X: 0.0, Y: 0.0, Width: 10_000.0, Height: 1_000.0 };
            let mut bounds = RectF::default();
            let _ = GdipMeasureString(
                self.graphics,
                &hstr,
                -1,
                font,
                &layout,
                format,
                &mut bounds,
                null_mut(),
                null_mut(),
            );
            if !format.is_null() {
                let _ = GdipDeleteStringFormat(format);
            }
            let _ = GdipDeleteFont(font);
            bounds.Width
        }
    }

    pub fn draw_text(&self, text: &str, rect: RectI32, size_px: f32, strong: bool, color_argb: u32, align: Align) {
        if text.is_empty() || rect.width() <= 0 {
            return;
        }
        unsafe {
            let font = self.make_font(text, size_px, strong);
            if font.is_null() {
                return;
            }
            let format = Self::make_format(match align {
                Align::Left => StringAlignmentNear,
                Align::Center => StringAlignmentCenter,
                Align::Right => StringAlignmentFar,
            });
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(color_argb, &mut brush).0 == 0 && !brush.is_null() {
                let hstr = HSTRING::from(text);
                let layout_rc = RectF {
                    X: rect.left as f32,
                    Y: rect.top as f32,
                    Width: rect.width().max(1) as f32,
                    Height: rect.height().max(1) as f32,
                };
                let _ = GdipDrawString(self.graphics, &hstr, -1, font, &layout_rc, format, brush as *mut GpBrush);
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }
            if !format.is_null() {
                let _ = GdipDeleteStringFormat(format);
            }
            let _ = GdipDeleteFont(font);
        }
    }

    /// Draws a window icon (alpha-correct) scaled into `rect`. `hicon` is borrowed.
    pub fn draw_icon(&self, hicon: isize, rect: RectI32) {
        if hicon == 0 {
            return;
        }
        unsafe {
            let mut ii = ICONINFO::default();
            if GetIconInfo(HICON(hicon as *mut _), &mut ii).is_err() {
                return;
            }
            if !ii.hbmColor.is_invalid() {
                let mut bm = BITMAP::default();
                GetObjectW(HGDIOBJ(ii.hbmColor.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
                let (w, h) = (bm.bmWidth, bm.bmHeight);
                if w > 0 && h > 0 && w <= 256 && h <= 256 {
                    let mut color = self.read_bitmap(ii.hbmColor, w, h);
                    if !color.iter().any(|p| p >> 24 != 0) {
                        // Icon without an alpha channel: transparency comes from the AND mask.
                        let mask = self.read_bitmap(ii.hbmMask, w, h);
                        for (c, m) in color.iter_mut().zip(mask.iter()) {
                            *c = (*c & 0x00FF_FFFF) | if m & 0x00FF_FFFF == 0 { 0xFF00_0000 } else { 0 };
                        }
                    }
                    let mut bmp: *mut GpBitmap = null_mut();
                    if GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_FORMAT_32BPP_ARGB, Some(color.as_ptr() as *const u8), &mut bmp).0 == 0
                        && !bmp.is_null()
                    {
                        let _ = GdipDrawImageRectI(self.graphics, bmp as *mut GpImage, rect.left, rect.top, rect.width(), rect.height());
                        let _ = GdipDisposeImage(bmp as *mut GpImage);
                    }
                }
            }
            if !ii.hbmColor.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
            }
            if !ii.hbmMask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
            }
        }
    }

    /// Top-down 32bpp copy of the first `h` rows of `hbm`.
    unsafe fn read_bitmap(&self, hbm: HBITMAP, w: i32, h: i32) -> Vec<u32> {
        let mut px = vec![0u32; (w * h) as usize];
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        GetDIBits(self.hdc_screen, hbm, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        px
    }

    /// Keycap width for `text` (DESIGN.md Keycap: min-width 18px, `pad_x` side padding).
    pub fn keycap_width(&self, text: &str, scale: f32, pad_x: f32) -> i32 {
        let tw = self.measure_text(text, 11.0 * scale, false);
        (tw + 2.0 * pad_x * scale).max(18.0 * scale).round() as i32
    }

    /// Draws a keycap at (x, y) with height `h`; returns its width.
    pub fn draw_keycap(&self, x: i32, y: i32, h: i32, text: &str, pal: &Palette, scale: f32, pad_x: f32) -> i32 {
        let w = self.keycap_width(text, scale, pad_x);
        let rect = RectI32::new(x, y, x + w, y + h);
        let r = 4.0 * scale;
        self.draw_round_rect(rect, r, Some(pal.key), Some((pal.key_stroke, 1.0)));
        // Second bottom pixel row gives the 2px "pressed key" bottom edge.
        self.draw_hline(x + r as i32, x + w - r as i32, y + h - 2, pal.key_stroke, 1.0);
        self.draw_text(text, RectI32::new(x, y, x + w, y + h - 1), 11.0 * scale, false, pal.text2, Align::Center);
        w
    }

    pub fn present(&self, hwnd: HWND, screen_x: i32, screen_y: i32) {
        // Mid-transition panels sit offset and translucent (anim::show / anim::hide).
        let (x, y, alpha) = crate::anim::placement(hwnd, screen_x, screen_y);
        unsafe {
            let pt_dst = POINT { x, y };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: self.width, cy: self.height };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(self.hdc_screen),
                Some(&pt_dst),
                Some(&sz),
                Some(self.hdc_mem),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredCanvas {
    /// Parks the canvas for the next frame: rebuilding a screen-sized bitmap, GDI+ context and
    /// fonts on every animation frame was the main cost of the overlays. Keeps the 4 latest sizes.
    fn drop(&mut self) {
        let spare = std::mem::ManuallyDrop::new(LayeredCanvas { ..*self });
        let evicted = SPARE.try_with(|s| {
            let mut v = s.borrow_mut();
            v.push(spare);
            (v.len() > 4).then(|| v.remove(0))
        });
        match evicted {
            Ok(Some(old)) => unsafe { old.free() },
            Ok(None) => {}
            Err(_) => unsafe { self.free() }, // thread shutting down
        }
    }
}

impl LayeredCanvas {
    unsafe fn free(&self) {
        unsafe {
            for ff in [self.font_family_latin, self.font_family_semibold, self.font_family_thai] {
                if !ff.is_null() {
                    let _ = GdipDeleteFontFamily(ff);
                }
            }
            if !self.graphics.is_null() {
                let _ = GdipDeleteGraphics(self.graphics);
            }
            let _ = SelectObject(self.hdc_mem, self.old_obj);
            let _ = DeleteObject(HGDIOBJ(self.hbmp.0));
            let _ = DeleteDC(self.hdc_mem);
            let _ = ReleaseDC(None, self.hdc_screen);
        }
    }
}

/// Flyout surface: painted shadow, solid fill, 1px hairline, 8px corners.
fn draw_surface(canvas: &LayeredCanvas, panel: RectI32, pal: &Palette, scale: f32, shadow: &[(f32, f32, f32)]) {
    let r = 8.0 * scale;
    canvas.draw_shadow(panel, r, scale, shadow);
    canvas.draw_round_rect(panel, r, Some(pal.surface), Some((pal.stroke, 1.0)));
}

/// Window rect = `panel` grown by the shadow margin; returns (window size, panel rect local to it).
fn with_shadow_margin(monitor: &MonitorInfo, panel_w: i32, panel_h: i32) -> (i32, i32, RectI32) {
    let m = px(monitor, SHADOW_MARGIN);
    (panel_w + 2 * m, panel_h + 2 * m, RectI32::new(m, m, m + panel_w, m + panel_h))
}

// ─── Drag-to-Snap overlay ────────────────────────────────────────────────────

/// Plain-language position of a zone for the drag status pill ("top right", "left", ...).
fn zone_name(z: &NormZone) -> String {
    let (cx, cy) = (z.x + z.w / 2.0, z.y + z.h / 2.0);
    let v = if z.h > 0.9 { "" } else if cy < 0.4 { "top" } else if cy > 0.6 { "bottom" } else { "middle" };
    let h = if z.w > 0.9 { "" } else if cx < 0.4 { "left" } else if cx > 0.6 { "right" } else { "center" };
    match (v, h) {
        ("", "") => "full screen".into(),
        ("", h) => h.into(),
        (v, "") => v.into(),
        (v, h) => format!("{v} {h}"),
    }
}

/// Renders the full-monitor zone overlay. `show_all_zones` = Drag-to-Snap (all zones plus the
/// status pill); otherwise only the hovered zone is shown (picker / Snap Assist preview).
/// `highlight` is the hovered zone's current (morphing) rect, local to the work area.
#[allow(clippy::too_many_arguments)]
pub fn paint_zone_overlay(
    hwnd: HWND,
    monitor: &MonitorInfo,
    layout: &Layout,
    gap_px: i32,
    outer_margin_px: i32,
    hovered_zone: Option<usize>,
    highlight: Option<RectI32>,
    show_all_zones: bool,
) -> Result<(), String> {
    let pal = theme::current();
    let s = monitor.dpi_scale;
    let wa = monitor.work_area;
    let canvas = LayeredCanvas::new(wa.width(), wa.height())?;
    canvas.clear(0x00000000);

    let local_wa = RectI32::new(0, 0, wa.width(), wa.height());
    let zones = compute_zone_rects(local_wa, layout, monitor.scale_px(outer_margin_px), monitor.scale_px(gap_px));
    let r = 8.0 * s;
    let ring = |z: &RectI32| RectI32::new(z.left - 1, z.top - 1, z.right + 1, z.bottom + 1);

    if show_all_zones {
        for z in &zones {
            canvas.draw_round_rect(ring(z), r + 1.0, None, Some((OVERLAY_ZONE_RING, 1.0)));
            canvas.draw_round_rect(*z, r, Some(OVERLAY_ZONE_FILL), Some((OVERLAY_ZONE_STROKE, 1.0)));
        }
    }
    if let Some(z) = highlight {
        canvas.draw_round_rect(ring(&z), r + 1.0, None, Some((OVERLAY_ZONE_RING, 1.0)));
        canvas.draw_round_rect(z, r, Some(pal.accent_tint()), Some((pal.accent, 2.0)));
        if show_all_zones {
            let name = hovered_zone.and_then(|i| layout.zones.get(i)).map(zone_name).unwrap_or_default();
            draw_drag_pill(&canvas, monitor, &pal, z.center().0, &name);
        }
    }

    canvas.present(hwnd, wa.left, wa.top);
    Ok(())
}

/// "Release to snap to <zone> | Esc Cancel", centred on `cx`, 24px below the work-area top.
fn draw_drag_pill(canvas: &LayeredCanvas, monitor: &MonitorInfo, pal: &Palette, cx: i32, zone: &str) {
    let s = monitor.dpi_scale;
    let p = |v: f32| px(monitor, v);
    let fs = 13.0 * s;
    let lead = "Release to snap to";
    let lead_w = canvas.measure_text(lead, fs, false).ceil() as i32;
    let space = p(3.5);
    let zone_w = canvas.measure_text(zone, fs, true).ceil() as i32;
    let key_w = canvas.keycap_width("Esc", s, 6.0);
    let cancel_w = canvas.measure_text("Cancel", fs, false).ceil() as i32;
    let content_w = lead_w + space + zone_w + p(10.) + 1 + p(10.) + key_w + p(6.) + cancel_w;
    let (w, h) = (content_w + p(28.), p(36.));
    let left = (cx - w / 2).clamp(p(8.), (canvas.width - w - p(8.)).max(p(8.)));
    let top = p(24.);
    let pill = RectI32::new(left, top, left + w, top + h);

    canvas.draw_shadow(pill, 8.0 * s, s, SHADOW_PILL);
    canvas.draw_round_rect(pill, 8.0 * s, Some(pal.surface), Some((pal.overlay_stroke, 1.0)));

    let (y0, y1) = (top, top + h);
    let mut x = left + p(14.);
    canvas.draw_text(lead, RectI32::new(x, y0, x + lead_w + 1, y1), fs, false, pal.text, Align::Left);
    x += lead_w + space;
    canvas.draw_text(zone, RectI32::new(x, y0, x + zone_w + 1, y1), fs, true, pal.text, Align::Left);
    x += zone_w + p(10.);
    canvas.draw_round_rect(RectI32::new(x, top + p(10.), x + 1, top + p(26.)), 0.5, Some(pal.overlay_stroke), None);
    x += 1 + p(10.);
    x += canvas.draw_keycap(x, top + p(8.), p(20.), "Esc", pal, s, 6.0) + p(6.);
    canvas.draw_text("Cancel", RectI32::new(x, y0, x + cancel_w + 1, y1), fs, false, pal.text2, Align::Left);
}

// ─── Snap layouts picker and maximize-hover flyout ───────────────────────────

/// Hit-test region for a clickable zone inside the picker window.
#[derive(Debug, Clone)]
pub struct PickerZoneHit {
    pub layout_idx: usize,
    pub zone_idx: usize,
    /// Coordinates relative to the picker window top-left.
    pub local_rect: RectI32,
}

/// Hit-test region for a Snap Assist window row.
#[derive(Debug, Clone)]
pub struct AssistItemHit {
    pub local_rect: RectI32,
}

pub struct PickerGeometry {
    pub screen_rect: RectI32,
    /// Visible panel, local to the window (the rest is shadow margin).
    pub panel: RectI32,
    /// One layout tile per layout, local.
    pub tiles: Vec<RectI32>,
    pub zone_hits: Vec<PickerZoneHit>,
    /// Maximize-hover flyout: no header, labels or hints.
    pub compact: bool,
}

/// Computes the picker on `monitor`. With `anchor` (the hovered maximize button) it is the compact
/// flyout opening just below it, centred and kept inside the work area; otherwise the full picker,
/// centred on the monitor.
pub fn compute_picker_geometry(monitor: &MonitorInfo, layouts: &[Layout], anchor: Option<(i32, i32)>) -> PickerGeometry {
    let p = |v: f32| px(monitor, v);
    let compact = anchor.is_some();
    let cols = 4;
    let rows = (layouts.len().max(1) as i32 + cols - 1) / cols;

    let (panel_w, pad_t, pad_x, pad_b, gap, tile_px, tile_pt, tile_pb) = if compact {
        (p(394.), p(6.), p(6.), p(6.), p(2.), p(6.), p(6.), p(6.))
    } else {
        (p(584.), p(14.), p(16.), p(16.), p(4.), p(8.), p(8.), p(6.))
    };
    let header_h = if compact { 0 } else { p(20.) + p(10.) };
    let label_h = if compact { 0 } else { p(6.) + p(18.) };
    let hint_h = if compact { 0 } else { p(12.) + 1 + p(12.) + p(18.) };

    let tile_w = (panel_w - 2 * pad_x - (cols - 1) * gap) / cols;
    let thumb_w = tile_w - 2 * tile_px;
    let wa = monitor.work_area;
    let thumb_h = (thumb_w as f32 * wa.height().max(1) as f32 / wa.width().max(1) as f32).round() as i32;
    let tile_h = tile_pt + thumb_h + label_h + tile_pb;
    let panel_h = pad_t + header_h + rows * tile_h + (rows - 1) * gap + hint_h + pad_b;
    let (win_w, win_h, panel) = with_shadow_margin(monitor, panel_w, panel_h);
    let m = panel.left;

    let (left, top) = match anchor {
        Some((ax, ay)) => (
            (ax - win_w / 2).clamp(wa.left, (wa.right - win_w).max(wa.left)),
            (ay + p(10.) - m).clamp(wa.top, (wa.bottom - win_h).max(wa.top)),
        ),
        None => (
            wa.left + (wa.width() - win_w) / 2,
            wa.top + ((wa.height() - win_h) / 5).max(p(24.)),
        ),
    };

    // Zones sit 1px (flyout) / 1.5px (picker) from each other and the tile edge.
    let zone_gap = if compact { p(2.) } else { p(3.) };
    let mut tiles = Vec::with_capacity(layouts.len());
    let mut zone_hits = Vec::new();
    for (layout_idx, layout) in layouts.iter().enumerate() {
        let (r, c) = (layout_idx as i32 / cols, layout_idx as i32 % cols);
        let tl = panel.left + pad_x + c * (tile_w + gap);
        let tt = panel.top + pad_t + header_h + r * (tile_h + gap);
        tiles.push(RectI32::new(tl, tt, tl + tile_w, tt + tile_h));
        let thumb = RectI32::new(tl + tile_px, tt + tile_pt, tl + tile_px + thumb_w, tt + tile_pt + thumb_h);
        for (zone_idx, local_rect) in compute_thumbnail_rects(thumb.inset(p(1.).max(1)), layout, zone_gap)
            .into_iter()
            .enumerate()
        {
            zone_hits.push(PickerZoneHit { layout_idx, zone_idx, local_rect });
        }
    }

    PickerGeometry {
        screen_rect: RectI32::new(left, top, left + win_w, top + win_h),
        panel,
        tiles,
        zone_hits,
        compact,
    }
}

pub fn paint_picker(
    hwnd: HWND,
    monitor: &MonitorInfo,
    layouts: &[Layout],
    target_title: &str,
    tile_highlight: Option<RectI32>,
    zone_highlight: Option<RectI32>,
    geom: &PickerGeometry,
) -> Result<(), String> {
    let pal = theme::current();
    let s = monitor.dpi_scale;
    let p = |v: f32| px(monitor, v);
    let canvas = LayeredCanvas::new(geom.screen_rect.width(), geom.screen_rect.height())?;
    canvas.clear(0x00000000);
    let panel = geom.panel;
    draw_surface(&canvas, panel, &pal, s, if geom.compact { SHADOW_FLYOUT } else { SHADOW_PICKER });

    if !geom.compact {
        let (y0, y1) = (panel.top + p(14.), panel.top + p(34.));
        let title_w = canvas.measure_text("Snap layouts", 14.0 * s, true).ceil() as i32;
        let tx = panel.left + p(16.);
        canvas.draw_text("Snap layouts", RectI32::new(tx, y0, tx + title_w + 1, y1), 14.0 * s, true, pal.text, Align::Left);
        let name = if target_title.is_empty() { "Active window" } else { target_title };
        let name_left = (tx + title_w + p(16.)).max(panel.right - p(16.) - p(360.));
        canvas.draw_text(name, RectI32::new(name_left, y0, panel.right - p(16.), y1), 12.0 * s, false, pal.text2, Align::Right);
    }

    if let Some(t) = tile_highlight {
        canvas.draw_round_rect(t, 6.0 * s, Some(pal.hover_tile), None);
    }
    for (li, tile) in geom.tiles.iter().enumerate() {
        if !geom.compact {
            let y = tile.bottom - p(6.) - p(18.);
            let mut x = tile.left + p(8.);
            if li < 9 {
                x += canvas.draw_keycap(x, y, p(18.), &(li + 1).to_string(), &pal, s, 4.0) + p(6.);
            }
            let name = layouts.get(li).map_or("", |l| l.name.as_str());
            canvas.draw_text(name, RectI32::new(x, y, tile.right - p(8.), y + p(18.)), 12.0 * s, false, pal.text2, Align::Left);
        }
    }

    for hit in &geom.zone_hits {
        canvas.draw_round_rect(hit.local_rect, 3.0 * s, Some(pal.zone), Some((pal.zone_stroke, 1.0)));
    }
    if let Some(z) = zone_highlight {
        canvas.draw_round_rect(z, 3.0 * s, Some(pal.accent), Some((pal.accent, 1.0)));
    }

    if !geom.compact {
        let divider_y = panel.bottom - p(16.) - p(18.) - p(12.) - 1;
        canvas.draw_hline(panel.left + p(16.), panel.right - p(16.), divider_y, pal.stroke, 1.0);
        let y = divider_y + 1 + p(12.);
        let n = layouts.len().min(9);
        let choose = if n > 1 { format!("1–{n}") } else { "1".to_string() };
        let hints: [(&[&str], &str); 4] = [
            (&[choose.as_str()], "Choose layout"),
            (&["←", "→"], "Pick zone"),
            (&["Enter"], "Snap"),
            (&["Esc"], "Close"),
        ];
        let mut x = panel.left + p(16.);
        for (keys, label) in hints {
            for k in keys {
                x += canvas.draw_keycap(x, y, p(18.), k, &pal, s, 4.0) + p(6.);
            }
            let lw = canvas.measure_text(label, 12.0 * s, false).ceil() as i32;
            canvas.draw_text(label, RectI32::new(x, y, (x + lw + 1).min(panel.right - p(16.)), y + p(18.)), 12.0 * s, false, pal.text2, Align::Left);
            x += lw + p(16.);
        }
    }

    canvas.present(hwnd, geom.screen_rect.left, geom.screen_rect.top);
    Ok(())
}

// ─── Snap Assist ──────────────────────────────────────────────────────────────

/// Snap Assist panel centred in the next empty zone: (window rect, row hits, "Leave empty" button),
/// hits and button local to the window.
pub fn compute_assist_geometry(
    monitor: &MonitorInfo,
    target_zone: RectI32,
    windows: &[WindowEntry],
) -> (RectI32, Vec<AssistItemHit>, RectI32) {
    let p = |v: f32| px(monitor, v);
    let n = windows.len().min(6) as i32;
    let heading_h = p(19.) + p(2.) + p(16.) + p(10.);
    let panel_w = p(340.).min((target_zone.width() - p(16.)).max(p(240.)));
    let panel_h = p(14.) + heading_h + n * p(40.) + (n - 1).max(0) * p(2.) + p(8.) + 1 + p(8.) + p(32.) + p(8.);
    let (win_w, win_h, panel) = with_shadow_margin(monitor, panel_w, panel_h);

    let hits = (0..n)
        .map(|i| {
            let y = panel.top + p(14.) + heading_h + i * (p(40.) + p(2.));
            AssistItemHit { local_rect: RectI32::new(panel.left + p(8.), y, panel.right - p(8.), y + p(40.)) }
        })
        .collect();
    let leave = RectI32::new(panel.right - p(16.) - p(104.), panel.bottom - p(8.) - p(32.), panel.right - p(16.), panel.bottom - p(8.));

    let left = target_zone.left + (target_zone.width() - win_w) / 2;
    let top = target_zone.top + (target_zone.height() - win_h) / 2;
    (RectI32::new(left, top, left + win_w, top + win_h), hits, leave)
}

/// `highlight` = the hover highlight's current (morphing) rect over a row or the "Leave empty"
/// button. `space` = (this space, total).
#[allow(clippy::too_many_arguments)]
pub fn paint_snap_assist(
    hwnd: HWND,
    monitor: &MonitorInfo,
    screen_rect: RectI32,
    windows: &[WindowEntry],
    hits: &[AssistItemHit],
    leave: RectI32,
    highlight: Option<RectI32>,
    space: (usize, usize),
) -> Result<(), String> {
    let pal = theme::current();
    let s = monitor.dpi_scale;
    let p = |v: f32| px(monitor, v);
    let (w, h) = (screen_rect.width(), screen_rect.height());
    let canvas = LayeredCanvas::new(w, h)?;
    canvas.clear(0x00000000);
    let m = px(monitor, SHADOW_MARGIN);
    let panel = RectI32::new(m, m, w - m, h - m);
    draw_surface(&canvas, panel, &pal, s, SHADOW_FLYOUT);

    let tx = panel.left + p(16.);
    let ty = panel.top + p(14.);
    canvas.draw_text("Choose a window for this space", RectI32::new(tx, ty, panel.right - p(16.), ty + p(19.)), 14.0 * s, true, pal.text, Align::Left);
    let caption = format!("Space {} of {}", space.0, space.1);
    canvas.draw_text(&caption, RectI32::new(tx, ty + p(21.), panel.right - p(16.), ty + p(37.)), 12.0 * s, false, pal.text2, Align::Left);

    // Button face first so the translucent highlight can glide over it as well as the rows.
    let divider_y = leave.top - p(8.) - 1;
    canvas.draw_hline(panel.left + p(8.), panel.right - p(8.), divider_y, pal.stroke, 1.0);
    canvas.draw_round_rect(leave, 4.0 * s, Some(pal.button), Some((pal.stroke, 1.0)));
    if let Some(r) = highlight {
        canvas.draw_round_rect(r, 4.0 * s, Some(pal.hover_row), None);
    }

    for (idx, hit) in hits.iter().enumerate() {
        let r = hit.local_rect;
        let icon = p(20.);
        let iy = r.top + (r.height() - icon) / 2;
        if let Some(win) = windows.get(idx) {
            canvas.draw_icon(get_window_icon(win.hwnd), RectI32::new(r.left + p(8.), iy, r.left + p(8.) + icon, iy + icon));
        }
        let key = (idx + 1).to_string();
        let kw = canvas.keycap_width(&key, s, 4.0);
        let kx = r.right - p(8.) - kw;
        canvas.draw_keycap(kx, r.top + (r.height() - p(18.)) / 2, p(18.), &key, &pal, s, 4.0);
        let title = windows.get(idx).map_or("Window", |win| win.title.as_str());
        let title_left = r.left + p(8.) + icon + p(12.);
        canvas.draw_text(title, RectI32::new(title_left, r.top, kx - p(12.), r.bottom), 13.0 * s, false, pal.text, Align::Left);
    }

    canvas.draw_text("Leave empty", leave, 13.0 * s, false, pal.text, Align::Center);
    let kw = canvas.keycap_width("Esc", s, 4.0);
    canvas.draw_keycap(leave.left - p(8.) - kw, leave.top + (leave.height() - p(18.)) / 2, p(18.), "Esc", &pal, s, 4.0);

    canvas.present(hwnd, screen_rect.left, screen_rect.top);
    Ok(())
}

// ─── Tray menu ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuIcon {
    None,
    Layout,
    Undo,
    File,
    Reload,
}

#[derive(Debug, Clone)]
pub struct MenuRow {
    /// WM_COMMAND id; 0 for separators.
    pub id: usize,
    /// Empty label = separator.
    pub label: String,
    /// Right-aligned shortcut or current value.
    pub value: String,
    pub icon: MenuIcon,
    pub enabled: bool,
    pub checked: bool,
    pub bold: bool,
    pub submenu: bool,
    /// Destructive (Exit): hovers red.
    pub danger: bool,
}

impl MenuRow {
    pub fn item(id: usize, label: &str, value: &str, icon: MenuIcon) -> Self {
        Self { id, label: label.into(), value: value.into(), icon, enabled: true, checked: false, bold: false, submenu: false, danger: false }
    }
    pub fn separator() -> Self {
        Self::item(0, "", "", MenuIcon::None)
    }
    pub fn is_separator(&self) -> bool {
        self.label.is_empty()
    }
    /// Can be hovered and activated.
    pub fn is_actionable(&self) -> bool {
        !self.is_separator() && self.enabled
    }
}

pub struct MenuGeometry {
    pub screen_rect: RectI32,
    pub panel: RectI32,
    /// One rect per row, local to the window.
    pub items: Vec<RectI32>,
}

pub enum MenuAnchor {
    /// Panel's bottom-right corner at this screen point (tray icon), kept in the work area.
    AboveLeftOf(i32, i32),
    /// Submenu beside this screen-space parent item, flipping left when there is no room.
    Beside(RectI32),
}

pub fn compute_menu_geometry(monitor: &MonitorInfo, rows: &[MenuRow], width: f32, anchor: MenuAnchor) -> MenuGeometry {
    let p = |v: f32| px(monitor, v);
    let pad = p(4.);
    let heights: Vec<i32> = rows.iter().map(|r| if r.is_separator() { p(9.) } else { p(32.) }).collect();
    let panel_w = p(width);
    let panel_h = 2 * pad + heights.iter().sum::<i32>();
    let (win_w, win_h, panel) = with_shadow_margin(monitor, panel_w, panel_h);
    let m = panel.left;

    let mut y = panel.top + pad;
    let items = heights
        .iter()
        .map(|&h| {
            let r = RectI32::new(panel.left + pad, y, panel.right - pad, y + h);
            y += h;
            r
        })
        .collect();

    let wa = monitor.work_area;
    let (mut pl, mut pt) = match anchor {
        MenuAnchor::AboveLeftOf(x, y) => (x - panel_w, y - panel_h),
        MenuAnchor::Beside(item) => {
            let gap = p(8.);
            let right_side = item.right + pad + gap;
            let pl = if right_side + panel_w <= wa.right { right_side } else { item.left - pad - gap - panel_w };
            (pl, item.top - pad)
        }
    };
    pl = pl.clamp(wa.left, (wa.right - panel_w).max(wa.left));
    pt = pt.clamp(wa.top, (wa.bottom - panel_h).max(wa.top));
    MenuGeometry {
        screen_rect: RectI32::new(pl - m, pt - m, pl - m + win_w, pt - m + win_h),
        panel,
        items,
    }
}

/// Windows' close-button hover red, in both themes.
const MENU_DANGER: u32 = 0xFFC42B1C;

/// `highlight` = the hover highlight's current (morphing) rect.
pub fn paint_menu(hwnd: HWND, monitor: &MonitorInfo, geom: &MenuGeometry, rows: &[MenuRow], highlight: Option<RectI32>) -> Result<(), String> {
    let pal = theme::current();
    let s = monitor.dpi_scale;
    let p = |v: f32| px(monitor, v);
    let canvas = LayeredCanvas::new(geom.screen_rect.width(), geom.screen_rect.height())?;
    canvas.clear(0x00000000);
    draw_surface(&canvas, geom.panel, &pal, s, SHADOW_MENU);
    // Row under the (morphing) highlight's centre: a danger row turns it red.
    let hot = highlight.and_then(|h| {
        let (cx, cy) = h.center();
        geom.items.iter().position(|r| r.contains(cx, cy)).filter(|&i| rows[i].danger)
    });
    if let Some(r) = highlight {
        canvas.draw_round_rect(r, 4.0 * s, Some(if hot.is_some() { MENU_DANGER } else { pal.hover_row }), None);
    }

    for (i, (row, r)) in rows.iter().zip(geom.items.iter()).enumerate() {
        if row.is_separator() {
            canvas.draw_hline(r.left, r.right, r.top + p(4.), pal.stroke, 1.0);
            continue;
        }
        let color = if hot == Some(i) { 0xFFFFFFFF } else if row.enabled { pal.text } else { pal.text_disabled };
        let ix = (r.left + p(10.)) as f32;
        let iy = (r.top + (r.height() - p(16.)) / 2) as f32;
        draw_menu_icon(&canvas, if row.checked { None } else { Some(row.icon) }, ix, iy, s, color);

        let mut value_right = r.right - p(12.);
        if row.submenu {
            let cx = (value_right - p(12.)) as f32;
            let cy = (r.top + (r.height() - p(12.)) / 2) as f32;
            let pt = |x: f32, y: f32| (cx + x * s, cy + y * s);
            canvas.draw_lines(&[pt(4.5, 2.5), pt(8.0, 6.0), pt(4.5, 9.5)], color, s);
            value_right -= p(12.) + p(8.);
        }
        let vw = canvas.measure_text(&row.value, 12.0 * s, false).ceil() as i32;
        let label_left = r.left + p(10.) + p(16.) + p(12.);
        let value_left = (value_right - vw - 1).max(label_left);
        if !row.value.is_empty() {
            let vcolor = if row.enabled { pal.text2 } else { pal.text_disabled };
            canvas.draw_text(&row.value, RectI32::new(value_left, r.top, value_right, r.bottom), 12.0 * s, false, vcolor, Align::Right);
        }
        let label_right = if row.value.is_empty() { value_right } else { value_left - p(16.) };
        canvas.draw_text(&row.label, RectI32::new(label_left, r.top, label_right, r.bottom), 13.0 * s, row.bold, color, Align::Left);
    }

    canvas.present(hwnd, geom.screen_rect.left, geom.screen_rect.top);
    Ok(())
}

/// 16px line icons from the approved menu comp (1px strokes); `None` draws the checkmark.
fn draw_menu_icon(canvas: &LayeredCanvas, icon: Option<MenuIcon>, x: f32, y: f32, s: f32, color: u32) {
    let pt = |px: f32, py: f32| (x + px * s, y + py * s);
    match icon {
        None => canvas.draw_lines(&[pt(3.0, 8.5), pt(6.5, 12.0), pt(13.0, 4.5)], color, 1.3 * s),
        Some(MenuIcon::None) => {}
        Some(MenuIcon::Layout) => {
            let (l, t) = pt(1.5, 2.5);
            canvas.draw_round_rect(
                RectI32::new(l.round() as i32, t.round() as i32, (l + 13.0 * s).round() as i32 + 1, (t + 11.0 * s).round() as i32 + 1),
                1.5 * s,
                None,
                Some((color, s)),
            );
            canvas.draw_lines(&[pt(8.0, 2.5), pt(8.0, 13.5)], color, s);
            canvas.draw_lines(&[pt(8.0, 8.0), pt(14.5, 8.0)], color, s);
        }
        Some(MenuIcon::Undo) => {
            canvas.draw_lines(&[pt(5.0, 4.5), pt(2.0, 7.5), pt(5.0, 10.5)], color, s);
            canvas.draw_lines(&[pt(2.0, 7.5), pt(10.0, 7.5)], color, s);
            let (ax, ay) = pt(6.0, 7.5);
            canvas.draw_arc(ax, ay, 8.0 * s, 8.0 * s, 270.0, 180.0, color, s);
            canvas.draw_lines(&[pt(10.0, 15.5), pt(7.0, 15.5)], color, s);
        }
        Some(MenuIcon::File) => {
            canvas.draw_lines(&[pt(4.0, 1.5), pt(10.0, 1.5), pt(13.0, 4.5), pt(13.0, 14.5), pt(4.0, 14.5), pt(4.0, 1.5)], color, s);
            canvas.draw_lines(&[pt(10.0, 1.5), pt(10.0, 4.5), pt(13.0, 4.5)], color, s);
            canvas.draw_lines(&[pt(6.0, 8.5), pt(11.0, 8.5)], color, s);
            canvas.draw_lines(&[pt(6.0, 11.0), pt(11.0, 11.0)], color, s);
        }
        Some(MenuIcon::Reload) => {
            let (ax, ay) = pt(2.5, 2.5);
            canvas.draw_arc(ax, ay, 11.0 * s, 11.0 * s, 0.0, 310.0, color, s);
            canvas.draw_lines(&[pt(12.0, 1.0), pt(12.0, 4.5), pt(8.5, 4.5)], color, s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::builtin_layouts;

    fn monitor() -> MonitorInfo {
        MonitorInfo {
            hmonitor: 0,
            name: "test".into(),
            bounds: RectI32::new(0, 0, 1920, 1080),
            work_area: RectI32::new(0, 0, 1920, 1040),
            dpi_scale: 1.0,
            is_primary: true,
        }
    }

    #[test]
    fn anchored_picker_stays_inside_work_area() {
        let m = monitor();
        let layouts = builtin_layouts();
        let wa = m.work_area;
        for anchor in [(0, 0), (1919, 0), (0, 1039), (1919, 1039), (960, 500), (-50, -50)] {
            let r = compute_picker_geometry(&m, &layouts, Some(anchor)).screen_rect;
            assert!(r.left >= wa.left && r.right <= wa.right, "{anchor:?} -> {r:?}");
            assert!(r.top >= wa.top && r.bottom <= wa.bottom, "{anchor:?} -> {r:?}");
        }
        // Unclamped case: opens just below the anchor, centred on it.
        let r = compute_picker_geometry(&m, &layouts, Some((960, 40))).screen_rect;
        assert!(r.top >= wa.top);
        assert!((r.left + r.right) / 2 - 960 <= 1);
    }

    #[test]
    fn picker_panel_matches_design_widths() {
        let m = monitor();
        let layouts = builtin_layouts();
        assert_eq!(compute_picker_geometry(&m, &layouts, None).panel.width(), 584);
        assert_eq!(compute_picker_geometry(&m, &layouts, Some((960, 40))).panel.width(), 394);
    }

    #[test]
    fn tray_menu_stays_in_work_area_above_cursor() {
        let m = monitor();
        let rows = vec![MenuRow::item(1, "A", "", MenuIcon::None), MenuRow::separator(), MenuRow::item(2, "B", "", MenuIcon::None)];
        let g = compute_menu_geometry(&m, &rows, 316.0, MenuAnchor::AboveLeftOf(1900, 1060));
        let off = g.screen_rect.left;
        let panel = RectI32::new(g.panel.left + off, g.panel.top + g.screen_rect.top, g.panel.right + off, g.panel.bottom + g.screen_rect.top);
        assert_eq!(panel.right, 1900);
        assert_eq!(panel.bottom, 1040);
        assert_eq!(g.items[1].height(), 9);
    }

    #[test]
    fn zone_names_read_naturally() {
        let n = |x, y, w, h| zone_name(&NormZone::new(x, y, w, h));
        assert_eq!(n(0.0, 0.0, 0.5, 1.0), "left");
        assert_eq!(n(0.5, 0.0, 0.5, 0.5), "top right");
        assert_eq!(n(0.25, 0.0, 0.5, 1.0), "center");
        assert_eq!(n(0.0, 0.5, 1.0, 0.5), "bottom");
        assert_eq!(n(0.0, 0.0, 1.0, 1.0), "full screen");
    }

    #[test]
    fn thai_detection_works() {
        assert!(contains_thai("สวัสดี"));
        assert!(contains_thai("hello สวัสดี world"));
        assert!(!contains_thai("hello world"));
        assert!(!contains_thai(""));
    }
}
