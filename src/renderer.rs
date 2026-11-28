use crate::layout::{compute_thumbnail_rects, compute_zone_rects, Layout, RectI32};
use crate::monitor::MonitorInfo;
use crate::window_mgr::WindowEntry;
use std::mem::size_of;
use std::ptr::null_mut;
use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, FontStyleBold, FontStyleRegular, GdipAddPathArc, GdipClosePathFigure,
    GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateFromHDC, GdipCreatePath,
    GdipCreatePen1, GdipCreateSolidFill, GdipCreateStringFormat, GdipDeleteBrush, GdipDeleteFont,
    GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen,
    GdipDeleteStringFormat, GdipDrawPath, GdipDrawString, GdipFillPath, GdipGraphicsClear,
    GdipSetSmoothingMode, GdipSetStringFormatAlign, GdipSetStringFormatLineAlign,
    GdipSetStringFormatTrimming, GdipSetTextRenderingHint, GdiplusShutdown, GdiplusStartup,
    GdiplusStartupInput, GpBrush,
    GpFont, GpFontFamily, GpGraphics, GpPath, GpPen, GpSolidFill, GpStringFormat, RectF,
    SmoothingModeAntiAlias, StringAlignmentCenter, StringAlignmentNear,
    StringTrimmingEllipsisCharacter, TextRenderingHintAntiAliasGridFit, Unit,
};
use windows::Win32::UI::WindowsAndMessaging::{
    UpdateLayeredWindow, ULW_ALPHA,
};

const UNIT_PIXEL: Unit = Unit(2i32);

// ─── Colour palette ──────────────────────────────────────────────────────────
// ARGB constants used throughout all three surfaces.
// Every colour is defined once here so a single change propagates everywhere.

/// Panel / overlay background — deep navy, 94 % opaque
const BG_PANEL: u32         = 0xF0141720;
/// Subtle separator / stroke inside the panel
const BG_BORDER: u32        = 0xFF252B3B;
/// Card resting fill
const CARD_FILL: u32        = 0xFF1A1E2C;
/// Card active / hovered fill
const CARD_FILL_HOV: u32    = 0xFF242A3D;
/// Card resting border
const CARD_BORDER: u32      = 0xFF2A3047;
/// Card hovered border — electric blue
const CARD_BORDER_HOV: u32  = 0xFF3D6EEA;
/// Zone thumbnail resting fill
const ZONE_FILL: u32        = 0xFF273047;
/// Zone thumbnail hovered fill
const ZONE_FILL_HOV: u32    = 0xFF2563EB;
/// Zone thumbnail resting border
const ZONE_BORDER: u32      = 0xFF3D506E;
/// Zone thumbnail hovered border
const ZONE_BORDER_HOV: u32  = 0xFF60A5FA;
/// Full-screen drag overlay — resting zone fill (semi-transparent)
const DRAG_FILL: u32        = 0x261E2878;
/// Full-screen drag overlay — hovered zone fill
const DRAG_FILL_HOV: u32    = 0x662563EB;
/// Full-screen drag overlay — resting zone stroke
const DRAG_STROKE: u32      = 0x704B6EBF;
/// Full-screen drag overlay — hovered zone stroke
const DRAG_STROKE_HOV: u32  = 0xFF60A5FA;
/// Zone number badge — resting background
const BADGE_FILL: u32       = 0xCC1D2235;
/// Zone number badge — hovered background
const BADGE_FILL_HOV: u32   = 0xEE2563EB;
/// Badge outer ring — always white at 50 %
const BADGE_RING: u32       = 0x55FFFFFF;
/// Primary text — near-white
const TEXT_PRIMARY: u32     = 0xFFF1F5F9;
/// Secondary text — muted slate
const TEXT_SECONDARY: u32   = 0xFF7B8BB0;
/// Dim text — footer hints
const TEXT_DIM: u32         = 0xFF4E5B75;
/// Accent blue — icon, active label
const TEXT_ACCENT: u32      = 0xFF60A5FA;
/// Active card label
const TEXT_LABEL_HOV: u32   = 0xFFE2E8F0;
/// Resting card label
const TEXT_LABEL: u32       = 0xFF8094B4;
/// Snap Assist item resting bg
const ASSIST_FILL: u32      = 0xFF1E2436;
/// Snap Assist item hovered bg
const ASSIST_FILL_HOV: u32  = 0xFF2563EB;
/// Snap Assist item resting border
const ASSIST_BORDER: u32    = 0xFF2D3550;
/// Snap Assist item hovered border
const ASSIST_BORDER_HOV: u32 = 0xFF60A5FA;
/// Panel outer ring / glow — faint blue rim on picker
const PANEL_RIM: u32        = 0xFF1E3060;

// ─── Thai-script detection ───────────────────────────────────────────────────

/// Returns true when `s` contains at least one Thai Unicode code point (U+0E00–U+0E7F).
fn contains_thai(s: &str) -> bool {
    s.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c))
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

// ─── Font family cache ───────────────────────────────────────────────────────

/// Attempts to resolve a font family by trying each name in order.
/// Returns the first successfully created `GpFontFamily`, or null.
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
    /// Font family for Latin / English text: "Instrument Sans" → "Segoe UI" fallback
    font_family_latin: *mut GpFontFamily,
    /// Font family for Thai text: "Google Sans" → "Leelawadee UI" → "Tahoma" fallback
    font_family_thai: *mut GpFontFamily,
    width: i32,
    height: i32,
}

impl LayeredCanvas {
    pub fn new(width: i32, height: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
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
            let _ = GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAliasGridFit);

            // Latin: Instrument Sans (user-installed) → Segoe UI Variable → Segoe UI → Arial
            let font_family_latin = resolve_font_family(&[
                "Instrument Sans",
                "Segoe UI Variable",
                "Segoe UI",
                "Arial",
            ]);

            // Thai: Google Sans (user-installed) → Leelawadee UI → Tahoma → Arial
            let font_family_thai = resolve_font_family(&[
                "Google Sans",
                "Leelawadee UI",
                "Leelawadee",
                "Tahoma",
                "Arial",
            ]);

            Ok(Self {
                hdc_screen,
                hdc_mem,
                hbmp,
                old_obj,
                graphics,
                font_family_latin,
                font_family_thai,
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

    /// Pick the appropriate font family for `text` (Thai vs Latin).
    fn font_family_for(&self, text: &str) -> *mut GpFontFamily {
        if contains_thai(text) && !self.font_family_thai.is_null() {
            self.font_family_thai
        } else {
            self.font_family_latin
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

    pub fn draw_round_rect(
        &self,
        rect: RectI32,
        radius: f32,
        fill_argb: Option<u32>,
        stroke_argb: Option<(u32, f32)>,
    ) {
        let w = rect.width() as f32;
        let h = rect.height() as f32;
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        unsafe {
            let path = Self::make_round_rect_path(rect.left as f32, rect.top as f32, w, h, radius);
            if path.is_null() {
                return;
            }
            if let Some(color) = fill_argb {
                let mut brush: *mut GpSolidFill = null_mut();
                if GdipCreateSolidFill(color, &mut brush).0 == 0 && !brush.is_null() {
                    let _ = GdipFillPath(self.graphics, brush as *mut GpBrush, path);
                    let _ = GdipDeleteBrush(brush as *mut GpBrush);
                }
            }
            if let Some((color, width)) = stroke_argb {
                let mut pen: *mut GpPen = null_mut();
                if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen).0 == 0 && !pen.is_null() {
                    let _ = GdipDrawPath(self.graphics, pen, path);
                    let _ = GdipDeletePen(pen);
                }
            }
            let _ = GdipDeletePath(path);
        }
    }

    /// Draw a horizontal separator line at y=`line_y` from x=`x0` to x=`x1`.
    pub fn draw_hline(&self, x0: i32, x1: i32, y: i32, color_argb: u32, width: f32) {
        unsafe {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(color_argb, width, UNIT_PIXEL, &mut pen).0 == 0 && !pen.is_null() {
                use windows::Win32::Graphics::GdiPlus::GdipDrawLine;
                let _ = GdipDrawLine(self.graphics, pen, x0 as f32, y as f32, x1 as f32, y as f32);
                let _ = GdipDeletePen(pen);
            }
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        rect: RectI32,
        size_px: f32,
        bold: bool,
        color_argb: u32,
        center: bool,
    ) {
        let ff = self.font_family_for(text);
        if ff.is_null() || text.is_empty() {
            return;
        }
        unsafe {
            let style = if bold { FontStyleBold.0 } else { FontStyleRegular.0 };
            let mut font: *mut GpFont = null_mut();
            if GdipCreateFont(ff, size_px, style, UNIT_PIXEL, &mut font).0 != 0
                || font.is_null()
            {
                return;
            }

            let mut format: *mut GpStringFormat = null_mut();
            if GdipCreateStringFormat(0, 0, &mut format).0 == 0 && !format.is_null() {
                let align = if center {
                    StringAlignmentCenter
                } else {
                    StringAlignmentNear
                };
                let _ = GdipSetStringFormatAlign(format, align);
                let _ = GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
                let _ = GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            }

            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(color_argb, &mut brush).0 == 0 && !brush.is_null() {
                let hstr = HSTRING::from(text);
                let layout_rc = RectF {
                    X: rect.left as f32,
                    Y: rect.top as f32,
                    Width: rect.width().max(1) as f32,
                    Height: rect.height().max(1) as f32,
                };
                let _ = GdipDrawString(
                    self.graphics,
                    &hstr,
                    -1,
                    font,
                    &layout_rc,
                    format,
                    brush as *mut GpBrush,
                );
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }

            if !format.is_null() {
                let _ = GdipDeleteStringFormat(format);
            }
            let _ = GdipDeleteFont(font);
        }
    }

    pub fn present(&self, hwnd: HWND, screen_x: i32, screen_y: i32) {
        unsafe {
            let pt_dst = POINT {
                x: screen_x,
                y: screen_y,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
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
    fn drop(&mut self) {
        unsafe {
            if !self.font_family_latin.is_null() {
                let _ = GdipDeleteFontFamily(self.font_family_latin);
            }
            if !self.font_family_thai.is_null() {
                let _ = GdipDeleteFontFamily(self.font_family_thai);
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

// ─── Zone overlay ─────────────────────────────────────────────────────────────

/// Renders the full-monitor transparent zone overlay (used for Drag-to-Snap and Picker hover preview).
pub fn paint_zone_overlay(
    hwnd: HWND,
    monitor: &MonitorInfo,
    layout: &Layout,
    gap_px: i32,
    outer_margin_px: i32,
    hovered_zone: Option<usize>,
    show_all_zones: bool,
) -> Result<(), String> {
    let wa = monitor.work_area;
    let canvas = LayeredCanvas::new(wa.width(), wa.height())?;
    canvas.clear(0x00000000);

    let gap = monitor.scale_px(gap_px);
    let margin = monitor.scale_px(outer_margin_px);
    let local_wa = RectI32::new(0, 0, wa.width(), wa.height());
    let zones = compute_zone_rects(local_wa, layout, margin, gap);

    for (idx, z) in zones.iter().enumerate() {
        let is_hovered = hovered_zone == Some(idx);
        if !show_all_zones && !is_hovered {
            continue;
        }

        // Zone body
        let radius = monitor.scale_px(12) as f32;
        let fill = if is_hovered { DRAG_FILL_HOV } else { DRAG_FILL };
        let stroke_w = if is_hovered {
            monitor.scale_px(2).max(2) as f32
        } else {
            monitor.scale_px(1).max(1) as f32
        };
        let stroke = if is_hovered { DRAG_STROKE_HOV } else { DRAG_STROKE };
        canvas.draw_round_rect(*z, radius, Some(fill), Some((stroke, stroke_w)));

        // Zone number badge — pill shape, centred in zone
        let badge_sz = monitor.scale_px(32);
        let (cx, cy) = z.center();
        let badge_rect = RectI32::new(
            cx - badge_sz / 2,
            cy - badge_sz / 2,
            cx + badge_sz / 2,
            cy + badge_sz / 2,
        );
        let badge_fill = if is_hovered { BADGE_FILL_HOV } else { BADGE_FILL };
        canvas.draw_round_rect(
            badge_rect,
            (badge_sz / 2) as f32,
            Some(badge_fill),
            Some((BADGE_RING, 1.0)),
        );
        let badge = format!("{}", idx + 1);
        canvas.draw_text(
            &badge,
            badge_rect,
            monitor.scale_px(13) as f32,
            true,
            0xFFFFFFFF,
            true,
        );
    }

    canvas.present(hwnd, wa.left, wa.top);
    Ok(())
}

// ─── Snap Picker ──────────────────────────────────────────────────────────────

/// Hit-test region for a clickable zone inside the Snap Layouts Picker window.
#[derive(Debug, Clone)]
pub struct PickerZoneHit {
    pub layout_idx: usize,
    pub zone_idx: usize,
    /// Coordinates relative to the picker window top-left.
    pub local_rect: RectI32,
}

/// Hit-test region for a Snap Assist window item.
#[derive(Debug, Clone)]
pub struct AssistItemHit {
    pub local_rect: RectI32,
}

pub struct PickerGeometry {
    pub screen_rect: RectI32,
    pub zone_hits: Vec<PickerZoneHit>,
}

/// Computes layout geometry for the Snap Picker panel on `monitor`.
/// With `anchor` (a screen point, e.g. the hovered maximize button) the panel opens just below
/// it, centred horizontally and kept inside the work area; otherwise it is centred on the monitor.
pub fn compute_picker_geometry(
    monitor: &MonitorInfo,
    layouts: &[Layout],
    anchor: Option<(i32, i32)>,
) -> PickerGeometry {
    let cols = layouts.len().clamp(1, 4) as i32;
    let rows = ((layouts.len() as i32) + cols - 1) / cols;

    let pad = monitor.scale_px(20);
    let header_h = monitor.scale_px(48);
    let footer_h = monitor.scale_px(28);
    let card_w = monitor.scale_px(172);
    let card_h = monitor.scale_px(112);
    let card_gap = monitor.scale_px(10);

    let panel_w = pad * 2 + cols * card_w + (cols - 1) * card_gap;
    let panel_h = pad + header_h + rows * card_h + (rows - 1) * card_gap + footer_h + pad;

    let wa = monitor.work_area;
    let (left, top) = match anchor {
        Some((ax, ay)) => (
            (ax - panel_w / 2).clamp(wa.left, (wa.right - panel_w).max(wa.left)),
            (ay + monitor.scale_px(10)).clamp(wa.top, (wa.bottom - panel_h).max(wa.top)),
        ),
        None => (
            wa.left + (wa.width() - panel_w) / 2,
            wa.top + ((wa.height() - panel_h) / 5).max(monitor.scale_px(24)),
        ),
    };

    let mut zone_hits = Vec::new();
    let thumb_pad = monitor.scale_px(10);
    let label_h = monitor.scale_px(22);
    let thumb_gap = monitor.scale_px(4).max(2);

    for (layout_idx, layout) in layouts.iter().enumerate() {
        let r = (layout_idx as i32) / cols;
        let c = (layout_idx as i32) % cols;
        let card_left = pad + c * (card_w + card_gap);
        let card_top = pad + header_h + r * (card_h + card_gap);

        let thumb_box = RectI32::new(
            card_left + thumb_pad,
            card_top + thumb_pad,
            card_left + card_w - thumb_pad,
            card_top + card_h - label_h - monitor.scale_px(6),
        );

        let thumbs = compute_thumbnail_rects(thumb_box, layout, thumb_gap);
        for (zone_idx, tr) in thumbs.into_iter().enumerate() {
            zone_hits.push(PickerZoneHit {
                layout_idx,
                zone_idx,
                local_rect: tr,
            });
        }
    }

    PickerGeometry {
        screen_rect: RectI32::new(left, top, left + panel_w, top + panel_h),
        zone_hits,
    }
}

pub fn paint_picker(
    hwnd: HWND,
    monitor: &MonitorInfo,
    layouts: &[Layout],
    target_title: &str,
    hovered: Option<(usize, usize)>,
    geom: &PickerGeometry,
) -> Result<(), String> {
    let w = geom.screen_rect.width();
    let h = geom.screen_rect.height();
    let canvas = LayeredCanvas::new(w, h)?;
    canvas.clear(0x00000000);

    // ── Panel background ──────────────────────────────────────────────────────
    // Outer blue rim gives the panel subtle lift from the desktop.
    let bg_rect = RectI32::new(1, 1, w - 1, h - 1);
    canvas.draw_round_rect(
        bg_rect,
        monitor.scale_px(16) as f32,
        Some(BG_PANEL),
        Some((PANEL_RIM, 1.5)),
    );

    let pad = monitor.scale_px(20);
    let header_h = monitor.scale_px(48);

    // ── Header ────────────────────────────────────────────────────────────────
    // "Snap Layouts" — primary heading, left-aligned, medium weight
    let title_sz = monitor.scale_px(15) as f32;
    let title_rect = RectI32::new(
        pad,
        pad / 2,
        pad + monitor.scale_px(200),
        pad / 2 + header_h - monitor.scale_px(4),
    );
    canvas.draw_text("Snap Layouts", title_rect, title_sz, true, TEXT_PRIMARY, false);

    // Target window name — right side, secondary colour, smaller
    let clean_title = if target_title.is_empty() {
        "Active Window".to_string()
    } else {
        target_title.to_string()
    };
    let target_w = w - pad - (pad + monitor.scale_px(210));
    if target_w > monitor.scale_px(60) {
        let target_rect = RectI32::new(
            pad + monitor.scale_px(210),
            pad / 2 + monitor.scale_px(2),
            w - pad,
            pad / 2 + header_h - monitor.scale_px(4),
        );
        canvas.draw_text(&clean_title, target_rect, monitor.scale_px(11) as f32, false, TEXT_SECONDARY, false);
    }

    // Separator line under header
    let sep_y = pad / 2 + header_h - monitor.scale_px(2);
    canvas.draw_hline(pad, w - pad, sep_y, BG_BORDER, 1.0);

    // ── Cards ─────────────────────────────────────────────────────────────────
    let cols = layouts.len().clamp(1, 4) as i32;
    let card_w = monitor.scale_px(172);
    let card_h = monitor.scale_px(112);
    let card_gap = monitor.scale_px(10);
    let header_off = monitor.scale_px(48);
    let label_h = monitor.scale_px(22);

    for (layout_idx, layout) in layouts.iter().enumerate() {
        let r = (layout_idx as i32) / cols;
        let c = (layout_idx as i32) % cols;
        let card_left = pad + c * (card_w + card_gap);
        let card_top = pad + header_off + r * (card_h + card_gap);
        let card_rect = RectI32::new(card_left, card_top, card_left + card_w, card_top + card_h);

        let card_active = hovered.map_or(false, |(l, _)| l == layout_idx);
        let card_fill = if card_active { CARD_FILL_HOV } else { CARD_FILL };
        let card_border_col = if card_active { CARD_BORDER_HOV } else { CARD_BORDER };
        let border_w = if card_active { 1.5 } else { 1.0 };

        canvas.draw_round_rect(
            card_rect,
            monitor.scale_px(10) as f32,
            Some(card_fill),
            Some((card_border_col, border_w)),
        );

        // Label — layout name, centred at bottom of card
        let label_rect = RectI32::new(
            card_left + monitor.scale_px(6),
            card_top + card_h - label_h - monitor.scale_px(4),
            card_left + card_w - monitor.scale_px(6),
            card_top + card_h - monitor.scale_px(2),
        );
        let label = layout.name.as_str();
        canvas.draw_text(
            label,
            label_rect,
            monitor.scale_px(10) as f32,
            card_active,
            if card_active { TEXT_LABEL_HOV } else { TEXT_LABEL },
            true,
        );
    }

    // ── Zone thumbnails ───────────────────────────────────────────────────────
    let zone_radius = monitor.scale_px(4) as f32;
    for hit in &geom.zone_hits {
        let is_hovered = hovered == Some((hit.layout_idx, hit.zone_idx));
        let fill = if is_hovered { ZONE_FILL_HOV } else { ZONE_FILL };
        let border = if is_hovered { ZONE_BORDER_HOV } else { ZONE_BORDER };
        let bw = if is_hovered { 1.5 } else { 1.0 };
        canvas.draw_round_rect(hit.local_rect, zone_radius, Some(fill), Some((border, bw)));
    }

    // ── Footer hint ───────────────────────────────────────────────────────────
    let footer_y = h - pad - monitor.scale_px(16);
    let footer_rect = RectI32::new(pad, footer_y, w - pad, h - pad / 2 + 2);
    canvas.draw_text(
        "Click zone to snap  ·  Arrows+Enter  ·  Esc to close",
        footer_rect,
        monitor.scale_px(10) as f32,
        false,
        TEXT_DIM,
        true,
    );

    canvas.present(hwnd, geom.screen_rect.left, geom.screen_rect.top);
    Ok(())
}

// ─── Snap Assist ──────────────────────────────────────────────────────────────

/// Computes geometry for the Snap Assist floating chooser inside the next unfilled zone.
pub fn compute_assist_geometry(
    monitor: &MonitorInfo,
    target_zone: RectI32,
    windows: &[WindowEntry],
) -> (RectI32, Vec<AssistItemHit>) {
    let max_items = windows.len().min(6);
    let pad = monitor.scale_px(14);
    let header_h = monitor.scale_px(34);
    let item_h = monitor.scale_px(36);
    let item_gap = monitor.scale_px(6);
    let footer_h = monitor.scale_px(26);

    let panel_w = monitor.scale_px(320).min((target_zone.width() - 16).max(240));
    let panel_h = pad * 2
        + header_h
        + (max_items as i32) * item_h
        + ((max_items as i32 - 1).max(0)) * item_gap
        + footer_h;

    let left = target_zone.left + (target_zone.width() - panel_w) / 2;
    let top = target_zone.top + (target_zone.height() - panel_h) / 2;

    let mut hits = Vec::with_capacity(max_items);
    for (idx, _win) in windows.iter().take(max_items).enumerate() {
        let y = pad + header_h + (idx as i32) * (item_h + item_gap);
        hits.push(AssistItemHit {
            local_rect: RectI32::new(pad, y, panel_w - pad, y + item_h),
        });
    }

    (
        RectI32::new(left, top, left + panel_w, top + panel_h),
        hits,
    )
}

pub fn paint_snap_assist(
    hwnd: HWND,
    monitor: &MonitorInfo,
    screen_rect: RectI32,
    windows: &[WindowEntry],
    hits: &[AssistItemHit],
    hovered_idx: Option<usize>,
    remaining_zones: usize,
) -> Result<(), String> {
    let w = screen_rect.width();
    let h = screen_rect.height();
    let canvas = LayeredCanvas::new(w, h)?;
    canvas.clear(0x00000000);

    // Panel background — same palette as picker, accent blue rim signals "pick next"
    canvas.draw_round_rect(
        RectI32::new(1, 1, w - 1, h - 1),
        monitor.scale_px(14) as f32,
        Some(BG_PANEL),
        Some((ZONE_BORDER_HOV, 1.5)),
    );

    let pad = monitor.scale_px(14);
    let header_h = monitor.scale_px(28);

    // Header: "Choose next window" with zone count badge
    let zone_count_str = if remaining_zones == 1 {
        "1 zone left".to_string()
    } else {
        format!("{remaining_zones} zones left")
    };
    let title = format!("Fill next zone  —  {zone_count_str}");
    canvas.draw_text(
        &title,
        RectI32::new(pad, pad / 2 + 2, w - pad, pad / 2 + header_h),
        monitor.scale_px(12) as f32,
        true,
        TEXT_ACCENT,
        false,
    );

    // Separator
    let sep_y = pad / 2 + header_h + monitor.scale_px(2);
    canvas.draw_hline(pad, w - pad, sep_y, BG_BORDER, 1.0);

    // Window list items
    for (idx, hit) in hits.iter().enumerate() {
        let is_hovered = hovered_idx == Some(idx);
        let fill = if is_hovered { ASSIST_FILL_HOV } else { ASSIST_FILL };
        let border = if is_hovered { ASSIST_BORDER_HOV } else { ASSIST_BORDER };
        let bw = if is_hovered { 1.5 } else { 1.0 };
        canvas.draw_round_rect(
            hit.local_rect,
            monitor.scale_px(7) as f32,
            Some(fill),
            Some((border, bw)),
        );

        // Index badge (1-based) on the left of the item
        let badge_sz = monitor.scale_px(18);
        let badge_x = hit.local_rect.left + monitor.scale_px(8);
        let (_, cy) = hit.local_rect.center();
        let badge_rect = RectI32::new(badge_x, cy - badge_sz / 2, badge_x + badge_sz, cy + badge_sz / 2);
        let badge_fill = if is_hovered { 0xBB3B82F6u32 } else { 0x552563EBu32 };
        canvas.draw_round_rect(badge_rect, (badge_sz / 2) as f32, Some(badge_fill), None);
        canvas.draw_text(
            &format!("{}", idx + 1),
            badge_rect,
            monitor.scale_px(10) as f32,
            true,
            0xFFFFFFFF,
            true,
        );

        // Window title — after the badge
        let title = windows
            .get(idx)
            .map(|win| win.title.as_str())
            .unwrap_or("Window");
        let text_rect = RectI32::new(
            badge_x + badge_sz + monitor.scale_px(8),
            hit.local_rect.top,
            hit.local_rect.right - monitor.scale_px(8),
            hit.local_rect.bottom,
        );
        canvas.draw_text(
            title,
            text_rect,
            monitor.scale_px(12) as f32,
            is_hovered,
            if is_hovered { TEXT_PRIMARY } else { 0xFFBDCCE0 },
            false,
        );
    }

    // Footer
    canvas.draw_text(
        "Click or 1–6  ·  Esc to finish",
        RectI32::new(pad, h - pad - monitor.scale_px(18), w - pad, h - pad / 2),
        monitor.scale_px(10) as f32,
        false,
        TEXT_DIM,
        true,
    );

    canvas.present(hwnd, screen_rect.left, screen_rect.top);
    Ok(())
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
    fn thai_detection_works() {
        assert!(contains_thai("สวัสดี"));
        assert!(contains_thai("hello สวัสดี world"));
        assert!(!contains_thai("hello world"));
        assert!(!contains_thai(""));
    }
}
