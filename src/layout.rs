use std::fmt;

/// Tiling layout algorithms matching kitty's built-in layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Tall,
    Fat,
    Grid,
    Horizontal,
    Vertical,
    Stack,
}

impl LayoutKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tall" => Some(Self::Tall),
            "fat" => Some(Self::Fat),
            "grid" => Some(Self::Grid),
            "horizontal" | "horiz" => Some(Self::Horizontal),
            "vertical" | "vert" => Some(Self::Vertical),
            "stack" => Some(Self::Stack),
            _ => None,
        }
    }

    pub fn parse_list(s: &str) -> Vec<Self> {
        let mut out = Vec::new();
        for tok in s.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
            let t = tok.trim();
            if t.is_empty() {
                continue;
            }
            if t == "*" || t.eq_ignore_ascii_case("all") {
                return Self::default_list();
            }
            if let Some(kind) = Self::parse(t)
                && !out.contains(&kind)
            {
                out.push(kind);
            }
        }
        if out.is_empty() {
            Self::default_list()
        } else {
            out
        }
    }

    pub fn default_list() -> Vec<Self> {
        vec![
            Self::Tall,
            Self::Fat,
            Self::Grid,
            Self::Horizontal,
            Self::Vertical,
            Self::Stack,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Tall => "tall",
            Self::Fat => "fat",
            Self::Grid => "grid",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::Stack => "stack",
        }
    }
}

impl fmt::Display for LayoutKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Simple axis-aligned rectangle in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PaneRect {
    #[inline]
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    #[inline]
    pub fn inset(self, amount: f32) -> Self {
        let a = amount.max(0.0);
        Self {
            x: self.x + a,
            y: self.y + a,
            width: (self.width - a * 2.0).max(0.0),
            height: (self.height - a * 2.0).max(0.0),
        }
    }
}

/// Computes outer pane rectangles for `count` panes inside `area`, applying `bias`
/// for `Tall`/`Fat` layouts and separating panes by `gap` pixels.
pub fn compute_layout(
    kind: LayoutKind,
    count: usize,
    active_idx: usize,
    area: PaneRect,
    bias: f32,
    gap: f32,
) -> Vec<PaneRect> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![area];
    }
    let gap = gap.max(0.0);
    let bias = bias.clamp(0.15, 0.85);

    match kind {
        LayoutKind::Stack => {
            let active = active_idx.min(count - 1);
            let mut out = vec![
                PaneRect {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                };
                count
            ];
            out[active] = area;
            out
        }
        LayoutKind::Horizontal => split_horizontal(area, count, gap),
        LayoutKind::Vertical => split_vertical(area, count, gap),
        LayoutKind::Tall => {
            let left_w = ((area.width - gap) * bias).round().max(1.0);
            let right_w = (area.width - gap - left_w).max(1.0);
            let mut out = Vec::with_capacity(count);
            out.push(PaneRect {
                x: area.x,
                y: area.y,
                width: left_w,
                height: area.height,
            });
            let right_area = PaneRect {
                x: area.x + left_w + gap,
                y: area.y,
                width: right_w,
                height: area.height,
            };
            out.extend(split_vertical(right_area, count - 1, gap));
            out
        }
        LayoutKind::Fat => {
            let top_h = ((area.height - gap) * bias).round().max(1.0);
            let bottom_h = (area.height - gap - top_h).max(1.0);
            let mut out = Vec::with_capacity(count);
            out.push(PaneRect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: top_h,
            });
            let bottom_area = PaneRect {
                x: area.x,
                y: area.y + top_h + gap,
                width: area.width,
                height: bottom_h,
            };
            out.extend(split_horizontal(bottom_area, count - 1, gap));
            out
        }
        LayoutKind::Grid => {
            let cols = (count as f64).sqrt().ceil() as usize;
            let rows = count.div_ceil(cols);
            let row_rects = split_vertical(area, rows, gap);
            let mut out = Vec::with_capacity(count);
            let mut remaining = count;
            for r in row_rects {
                let in_row = remaining.min(cols);
                out.extend(split_horizontal(r, in_row, gap));
                remaining -= in_row;
            }
            out
        }
    }
}

fn split_horizontal(area: PaneRect, count: usize, gap: f32) -> Vec<PaneRect> {
    let total_gap = gap * count.saturating_sub(1) as f32;
    let usable = (area.width - total_gap).max(count as f32);
    let each = (usable / count as f32).floor();
    let mut out = Vec::with_capacity(count);
    let mut x = area.x;
    for i in 0..count {
        let w = if i + 1 == count {
            (area.x + area.width - x).max(1.0)
        } else {
            each
        };
        out.push(PaneRect {
            x,
            y: area.y,
            width: w,
            height: area.height,
        });
        x += w + gap;
    }
    out
}

fn split_vertical(area: PaneRect, count: usize, gap: f32) -> Vec<PaneRect> {
    let total_gap = gap * count.saturating_sub(1) as f32;
    let usable = (area.height - total_gap).max(count as f32);
    let each = (usable / count as f32).floor();
    let mut out = Vec::with_capacity(count);
    let mut y = area.y;
    for i in 0..count {
        let h = if i + 1 == count {
            (area.y + area.height - y).max(1.0)
        } else {
            each
        };
        out.push(PaneRect {
            x: area.x,
            y,
            width: area.width,
            height: h,
        });
        y += h + gap;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: PaneRect = PaneRect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 600.0,
    };

    #[test]
    fn tall_layout_splits_left_and_right_stack() {
        let r = compute_layout(LayoutKind::Tall, 3, 0, AREA, 0.5, 4.0);
        assert_eq!(r.len(), 3);
        assert!((r[0].width - 498.0).abs() < 1.0);
        assert_eq!(r[0].height, 600.0);
        assert!((r[1].x - 502.0).abs() < 1.0);
        assert!((r[1].height - 298.0).abs() < 1.0);
        assert!((r[2].y - 302.0).abs() < 1.0);
    }

    #[test]
    fn grid_layout_fills_all_panes() {
        let r = compute_layout(LayoutKind::Grid, 3, 0, AREA, 0.5, 0.0);
        assert_eq!(r.len(), 3);
        // 3 panes -> 2 cols, 2 rows: top row has 2 panes, bottom row spans full width
        assert_eq!(r[0].width, 500.0);
        assert_eq!(r[1].width, 500.0);
        assert_eq!(r[2].width, 1000.0);
    }

    #[test]
    fn stack_shows_only_active() {
        let r = compute_layout(LayoutKind::Stack, 3, 1, AREA, 0.5, 4.0);
        assert!(r[0].is_empty());
        assert_eq!(r[1], AREA);
        assert!(r[2].is_empty());
    }
}
