use serde::{Deserialize, Serialize};

/// Integer screen rectangle in physical screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RectI32 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI32 {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn inset(&self, margin: i32) -> Self {
        let left = self.left + margin;
        let top = self.top + margin;
        let right = (self.right - margin).max(left + 1);
        let bottom = (self.bottom - margin).max(top + 1);
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// A normalized snap zone within `[0.0, 1.0]` of a monitor's work area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormZone {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl NormZone {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            label: None,
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn is_valid(&self) -> bool {
        self.w > 0.0
            && self.h > 0.0
            && self.x >= 0.0
            && self.y >= 0.0
            && (self.x + self.w) <= 1.001
            && (self.y + self.h) <= 1.001
    }
}

/// A named snap layout preset containing one or more zones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub zones: Vec<NormZone>,
}

/// Built-in Windows 11-inspired Snap Layout presets.
pub fn builtin_layouts() -> Vec<Layout> {
    vec![
        Layout {
            id: "split-50-50".to_string(),
            name: "50 / 50 Split".to_string(),
            description: "Two equal side-by-side columns".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 0.5, 1.0).with_label("Left"),
                NormZone::new(0.5, 0.0, 0.5, 1.0).with_label("Right"),
            ],
        },
        Layout {
            id: "split-65-35".to_string(),
            name: "Focus 65 / 35".to_string(),
            description: "Wide primary left column with compact sidebar".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 0.65, 1.0).with_label("Primary"),
                NormZone::new(0.65, 0.0, 0.35, 1.0).with_label("Side"),
            ],
        },
        Layout {
            id: "thirds".to_string(),
            name: "Three Columns".to_string(),
            description: "Three equal vertical columns".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 1.0 / 3.0, 1.0).with_label("1"),
                NormZone::new(1.0 / 3.0, 0.0, 1.0 / 3.0, 1.0).with_label("2"),
                NormZone::new(2.0 / 3.0, 0.0, 1.0 / 3.0, 1.0).with_label("3"),
            ],
        },
        Layout {
            id: "main-two-right".to_string(),
            name: "Main + 2 Stacked".to_string(),
            description: "Half-screen primary left with two stacked right zones".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 0.5, 1.0).with_label("Main"),
                NormZone::new(0.5, 0.0, 0.5, 0.5).with_label("Top R"),
                NormZone::new(0.5, 0.5, 0.5, 0.5).with_label("Bot R"),
            ],
        },
        Layout {
            id: "grid-2x2".to_string(),
            name: "2x2 Grid".to_string(),
            description: "Four equal quadrant zones".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 0.5, 0.5).with_label("TL"),
                NormZone::new(0.5, 0.0, 0.5, 0.5).with_label("TR"),
                NormZone::new(0.0, 0.5, 0.5, 0.5).with_label("BL"),
                NormZone::new(0.5, 0.5, 0.5, 0.5).with_label("BR"),
            ],
        },
        Layout {
            id: "center-focus".to_string(),
            name: "Center Focus".to_string(),
            description: "25% / 50% / 25% ultrawide focus layout".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 0.25, 1.0).with_label("Left"),
                NormZone::new(0.25, 0.0, 0.5, 1.0).with_label("Center"),
                NormZone::new(0.75, 0.0, 0.25, 1.0).with_label("Right"),
            ],
        },
        Layout {
            id: "grid-3x2".to_string(),
            name: "3x2 Grid".to_string(),
            description: "Six equal zones across three columns and two rows".to_string(),
            zones: vec![
                NormZone::new(0.0, 0.0, 1.0 / 3.0, 0.5),
                NormZone::new(1.0 / 3.0, 0.0, 1.0 / 3.0, 0.5),
                NormZone::new(2.0 / 3.0, 0.0, 1.0 / 3.0, 0.5),
                NormZone::new(0.0, 0.5, 1.0 / 3.0, 0.5),
                NormZone::new(1.0 / 3.0, 0.5, 1.0 / 3.0, 0.5),
                NormZone::new(2.0 / 3.0, 0.5, 1.0 / 3.0, 0.5),
            ],
        },
    ]
}

/// Computes exact physical pixel rectangles for every zone of `layout` inside `work_area`.
///
/// `outer_margin_px` is applied around the perimeter of `work_area`.
/// `gap_px` is split evenly on interior edges between adjacent zones.
pub fn compute_zone_rects(
    work_area: RectI32,
    layout: &Layout,
    outer_margin_px: i32,
    gap_px: i32,
) -> Vec<RectI32> {
    let margin = outer_margin_px.max(0);
    let gap = gap_px.max(0);
    let inner = work_area.inset(margin);
    let inner_w = inner.width() as f32;
    let inner_h = inner.height() as f32;

    let half_gap_leading = gap / 2;
    let half_gap_trailing = gap - half_gap_leading;
    const EPS: f32 = 0.001;

    layout
        .zones
        .iter()
        .map(|z| {
            let x0 = z.x.clamp(0.0, 1.0);
            let y0 = z.y.clamp(0.0, 1.0);
            let x1 = (z.x + z.w).clamp(0.0, 1.0);
            let y1 = (z.y + z.h).clamp(0.0, 1.0);

            let mut left = inner.left + (x0 * inner_w).round() as i32;
            let mut top = inner.top + (y0 * inner_h).round() as i32;
            let mut right = inner.left + (x1 * inner_w).round() as i32;
            let mut bottom = inner.top + (y1 * inner_h).round() as i32;

            if x0 > EPS {
                left += half_gap_leading;
            }
            if x1 < 1.0 - EPS {
                right -= half_gap_trailing;
            }
            if y0 > EPS {
                top += half_gap_leading;
            }
            if y1 < 1.0 - EPS {
                bottom -= half_gap_trailing;
            }

            RectI32::new(
                left,
                top,
                right.max(left + 1),
                bottom.max(top + 1),
            )
        })
        .collect()
}

/// Computes preview thumbnails inside an arbitrary container rectangle (used in the Snap Picker UI).
pub fn compute_thumbnail_rects(container: RectI32, layout: &Layout, gap_px: i32) -> Vec<RectI32> {
    compute_zone_rects(container, layout, 0, gap_px)
}

/// Finds the zone index containing `(x, y)` or within `gap_tolerance` pixels of a zone edge.
pub fn hit_test_zone(rects: &[RectI32], x: i32, y: i32, gap_tolerance: i32) -> Option<usize> {
    if let Some(idx) = rects.iter().position(|r| r.contains(x, y)) {
        return Some(idx);
    }
    if gap_tolerance <= 0 {
        return None;
    }
    let mut best: Option<(usize, i64)> = None;
    let max_dist_sq = (gap_tolerance as i64) * (gap_tolerance as i64);
    for (idx, r) in rects.iter().enumerate() {
        let dx = if x < r.left {
            (r.left - x) as i64
        } else if x >= r.right {
            (x - r.right + 1) as i64
        } else {
            0
        };
        let dy = if y < r.top {
            (r.top - y) as i64
        } else if y >= r.bottom {
            (y - r.bottom + 1) as i64
        } else {
            0
        };
        let dist_sq = dx * dx + dy * dy;
        if dist_sq <= max_dist_sq && best.map_or(true, |(_, d)| dist_sq < d) {
            best = Some((idx, dist_sq));
        }
    }
    best.map(|(idx, _)| idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_layouts_are_valid_and_unique() {
        let layouts = builtin_layouts();
        assert!(!layouts.is_empty());
        let mut ids = std::collections::HashSet::new();
        for layout in &layouts {
            assert!(ids.insert(&layout.id), "duplicate layout id: {}", layout.id);
            assert!(!layout.zones.is_empty(), "empty layout: {}", layout.id);
            for zone in &layout.zones {
                assert!(zone.is_valid(), "invalid zone in {}: {:?}", layout.id, zone);
            }
        }
    }

    #[test]
    fn split_50_50_has_exact_gap_and_outer_margins() {
        let work = RectI32::new(0, 0, 1920, 1040);
        let layouts = builtin_layouts();
        let split = layouts.iter().find(|l| l.id == "split-50-50").unwrap();
        let rects = compute_zone_rects(work, split, 10, 8);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].left, 10);
        assert_eq!(rects[0].top, 10);
        assert_eq!(rects[0].bottom, 1030);
        assert_eq!(rects[1].right, 1910);
        assert_eq!(rects[1].top, 10);
        assert_eq!(rects[1].bottom, 1030);
        assert_eq!(rects[1].left - rects[0].right, 8);
    }

    #[test]
    fn grid_2x2_covers_all_four_quadrants_without_overlap() {
        let work = RectI32::new(1920, 0, 3840, 1080);
        let layouts = builtin_layouts();
        let grid = layouts.iter().find(|l| l.id == "grid-2x2").unwrap();
        let rects = compute_zone_rects(work, grid, 0, 10);
        assert_eq!(rects.len(), 4);
        assert_eq!(rects[1].left - rects[0].right, 10);
        assert_eq!(rects[2].top - rects[0].bottom, 10);
        assert_eq!(rects[3].left - rects[2].right, 10);
        assert_eq!(rects[3].top - rects[1].bottom, 10);
    }

    #[test]
    fn hit_test_zone_finds_inside_and_within_gap() {
        let work = RectI32::new(0, 0, 1000, 1000);
        let layouts = builtin_layouts();
        let split = layouts.iter().find(|l| l.id == "split-50-50").unwrap();
        let rects = compute_zone_rects(work, split, 0, 10);
        assert_eq!(hit_test_zone(&rects, 100, 500, 0), Some(0));
        assert_eq!(hit_test_zone(&rects, 900, 500, 0), Some(1));
        assert_eq!(hit_test_zone(&rects, 500, 500, 0), None);
        assert!(hit_test_zone(&rects, 500, 500, 10).is_some());
    }
}
