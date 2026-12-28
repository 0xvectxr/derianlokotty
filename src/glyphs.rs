use gpui::{Bounds, Corners, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};

/// Returns `true` if `ch` is handled by the pixel-snapped builtin glyph renderer.
#[inline]
pub fn is_builtin_glyph(ch: char) -> bool {
    let code = ch as u32;
    matches!(
        code,
        0x2500..=0x257F // Box Drawing
            | 0x2580..=0x259F // Block Elements
            | 0x2800..=0x28FF // Braille Patterns
            | 0xE0B0..=0xE0BF // Powerline symbols
    )
}

/// Paints a builtin glyph directly using GPUI quads and vector paths.
/// Returns `true` if the glyph was drawn, `false` to fall back to font shaping.
pub fn paint_builtin_glyph(
    window: &mut Window,
    ch: char,
    bounds: Bounds<Pixels>,
    color: Hsla,
) -> bool {
    let code = ch as u32;
    match code {
        0x2500..=0x257F => paint_box_drawing(window, ch, bounds, color),
        0x2580..=0x259F => paint_block_element(window, ch, bounds, color),
        0x2800..=0x28FF => paint_braille(window, code - 0x2800, bounds, color),
        0xE0B0..=0xE0BF => paint_powerline(window, code, bounds, color),
        _ => false,
    }
}

#[inline]
fn rect(window: &mut Window, x: f32, y: f32, w: f32, h: f32, color: Hsla) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    window.paint_quad(fill(
        Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
        color,
    ));
}

#[inline]
fn line_path(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    stroke_width: f32,
    color: Hsla,
) {
    let mut b = PathBuilder::stroke(px(stroke_width));
    b.move_to(from);
    b.line_to(to);
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn paint_block_element(window: &mut Window, ch: char, bounds: Bounds<Pixels>, color: Hsla) -> bool {
    let x = f32::from(bounds.origin.x);
    let y = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    match ch {
        // Upper half / lower eighths
        '\u{2580}' => rect(window, x, y, w, h * 0.5, color),
        '\u{2581}'..='\u{2587}' => {
            let n = (ch as u32 - 0x2580) as f32 / 8.0;
            let bh = h * n;
            rect(window, x, y + h - bh, w, bh, color);
        }
        // Full block
        '\u{2588}' => rect(window, x, y, w, h, color),
        // Left seven-eighths down to one-eighth
        '\u{2589}'..='\u{258F}' => {
            let n = (8 - (ch as u32 - 0x2588)) as f32 / 8.0;
            rect(window, x, y, w * n, h, color);
        }
        // Right half
        '\u{2590}' => rect(window, x + w * 0.5, y, w * 0.5, h, color),
        // Shades: light (25%), medium (50%), dark (75%)
        '\u{2591}' => rect(window, x, y, w, h, color.opacity(0.25)),
        '\u{2592}' => rect(window, x, y, w, h, color.opacity(0.50)),
        '\u{2593}' => rect(window, x, y, w, h, color.opacity(0.75)),
        // Upper one-eighth / right one-eighth
        '\u{2594}' => rect(window, x, y, w, h * 0.125, color),
        '\u{2595}' => rect(window, x + w * 0.875, y, w * 0.125, h, color),
        // Quadrants
        '\u{2596}' => rect(window, x, y + h * 0.5, w * 0.5, h * 0.5, color),
        '\u{2597}' => rect(window, x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, color),
        '\u{2598}' => rect(window, x, y, w * 0.5, h * 0.5, color),
        '\u{2599}' => {
            rect(window, x, y, w * 0.5, h, color);
            rect(window, x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, color);
        }
        '\u{259A}' => {
            rect(window, x, y, w * 0.5, h * 0.5, color);
            rect(window, x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, color);
        }
        '\u{259B}' => {
            rect(window, x, y, w, h * 0.5, color);
            rect(window, x, y + h * 0.5, w * 0.5, h * 0.5, color);
        }
        '\u{259C}' => {
            rect(window, x, y, w, h * 0.5, color);
            rect(window, x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, color);
        }
        '\u{259D}' => rect(window, x + w * 0.5, y, w * 0.5, h * 0.5, color),
        '\u{259E}' => {
            rect(window, x + w * 0.5, y, w * 0.5, h * 0.5, color);
            rect(window, x, y + h * 0.5, w * 0.5, h * 0.5, color);
        }
        '\u{259F}' => {
            rect(window, x + w * 0.5, y, w * 0.5, h, color);
            rect(window, x, y + h * 0.5, w * 0.5, h * 0.5, color);
        }
        _ => return false,
    }
    true
}

fn paint_braille(window: &mut Window, bits: u32, bounds: Bounds<Pixels>, color: Hsla) -> bool {
    if bits == 0 {
        return true;
    }
    let x = f32::from(bounds.origin.x);
    let y = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let dot_w = (w * 0.24).max(1.25);
    let dot_h = (h * 0.13).max(1.25);
    let radius = dot_w.min(dot_h) * 0.5;
    let col_x = [x + w * 0.28 - dot_w * 0.5, x + w * 0.72 - dot_w * 0.5];
    let row_y = [
        y + h * 0.14 - dot_h * 0.5,
        y + h * 0.38 - dot_h * 0.5,
        y + h * 0.62 - dot_h * 0.5,
        y + h * 0.86 - dot_h * 0.5,
    ];

    // Unicode braille bit layout:
    // bit 0: (0,0), bit 1: (0,1), bit 2: (0,2), bit 6: (0,3)
    // bit 3: (1,0), bit 4: (1,1), bit 5: (1,2), bit 7: (1,3)
    const MAP: [(u32, usize, usize); 8] = [
        (0, 0, 0),
        (1, 0, 1),
        (2, 0, 2),
        (3, 1, 0),
        (4, 1, 1),
        (5, 1, 2),
        (6, 0, 3),
        (7, 1, 3),
    ];
    for (bit, c, r) in MAP {
        if (bits & (1 << bit)) != 0 {
            let mut q = fill(
                Bounds::new(point(px(col_x[c]), px(row_y[r])), size(px(dot_w), px(dot_h))),
                color,
            );
            q.corner_radii = Corners::all(px(radius));
            window.paint_quad(q);
        }
    }
    true
}

fn paint_powerline(window: &mut Window, code: u32, bounds: Bounds<Pixels>, color: Hsla) -> bool {
    let x = f32::from(bounds.origin.x);
    let y = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let stroke = (h / 18.0).clamp(1.0, 2.0);
    let cy = y + h * 0.5;

    match code {
        // Solid right triangle
        0xE0B0 => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x), px(y)));
            b.line_to(point(px(x + w), px(cy)));
            b.line_to(point(px(x), px(y + h)));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Thin right chevron
        0xE0B1 => {
            let mut b = PathBuilder::stroke(px(stroke));
            b.move_to(point(px(x), px(y)));
            b.line_to(point(px(x + w * 0.85), px(cy)));
            b.line_to(point(px(x), px(y + h)));
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Solid left triangle
        0xE0B2 => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x + w), px(y)));
            b.line_to(point(px(x), px(cy)));
            b.line_to(point(px(x + w), px(y + h)));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Thin left chevron
        0xE0B3 => {
            let mut b = PathBuilder::stroke(px(stroke));
            b.move_to(point(px(x + w), px(y)));
            b.line_to(point(px(x + w * 0.15), px(cy)));
            b.line_to(point(px(x + w), px(y + h)));
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Right rounded cap
        0xE0B4 => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x), px(y)));
            b.cubic_bezier_to(
                point(px(x), px(y + h)),
                point(px(x + w * 1.15), px(y)),
                point(px(x + w * 1.15), px(y + h)),
            );
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Thin right rounded cap
        0xE0B5 => {
            let mut b = PathBuilder::stroke(px(stroke));
            b.move_to(point(px(x), px(y)));
            b.cubic_bezier_to(
                point(px(x), px(y + h)),
                point(px(x + w * 1.05), px(y)),
                point(px(x + w * 1.05), px(y + h)),
            );
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Left rounded cap
        0xE0B6 => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x + w), px(y)));
            b.cubic_bezier_to(
                point(px(x + w), px(y + h)),
                point(px(x - w * 0.15), px(y)),
                point(px(x - w * 0.15), px(y + h)),
            );
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Thin left rounded cap
        0xE0B7 => {
            let mut b = PathBuilder::stroke(px(stroke));
            b.move_to(point(px(x + w), px(y)));
            b.cubic_bezier_to(
                point(px(x + w), px(y + h)),
                point(px(x - w * 0.05), px(y)),
                point(px(x - w * 0.05), px(y + h)),
            );
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        // Diagonal triangles (E0B8..=E0BF)
        0xE0B8 => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x), px(y)));
            b.line_to(point(px(x + w), px(y + h)));
            b.line_to(point(px(x), px(y + h)));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        0xE0B9 => {
            line_path(window, point(px(x), px(y)), point(px(x + w), px(y + h)), stroke, color);
            true
        }
        0xE0BA => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x + w), px(y)));
            b.line_to(point(px(x + w), px(y + h)));
            b.line_to(point(px(x), px(y + h)));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        0xE0BB => {
            line_path(window, point(px(x + w), px(y)), point(px(x), px(y + h)), stroke, color);
            true
        }
        0xE0BC => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x), px(y)));
            b.line_to(point(px(x + w), px(y)));
            b.line_to(point(px(x), px(y + h)));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        0xE0BD => {
            line_path(window, point(px(x), px(y + h)), point(px(x + w), px(y)), stroke, color);
            true
        }
        0xE0BE => {
            let mut b = PathBuilder::fill();
            b.move_to(point(px(x), px(y)));
            b.line_to(point(px(x + w), px(y)));
            b.line_to(point(px(x + w), px(y + h)));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            true
        }
        0xE0BF => {
            line_path(window, point(px(x), px(y)), point(px(x + w), px(y + h)), stroke, color);
            true
        }
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    None,
    Light,
    Heavy,
    Double,
}

fn paint_box_drawing(window: &mut Window, ch: char, bounds: Bounds<Pixels>, color: Hsla) -> bool {
    let x = f32::from(bounds.origin.x);
    let y = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let light = (h / 16.0).round().max(1.0);
    let heavy = (light * 2.0).max(2.0);
    let gap = light.max(1.5);
    let cx = (x + w * 0.5).round();
    let cy = (y + h * 0.5).round();

    // Dashed lines
    match ch {
        '\u{2504}' | '\u{2505}' => {
            let t = if ch == '\u{2505}' { heavy } else { light };
            paint_h_dashes(window, x, w, cy - t * 0.5, t, 3, color);
            return true;
        }
        '\u{2508}' | '\u{2509}' => {
            let t = if ch == '\u{2509}' { heavy } else { light };
            paint_h_dashes(window, x, w, cy - t * 0.5, t, 4, color);
            return true;
        }
        '\u{254C}' | '\u{254D}' => {
            let t = if ch == '\u{254D}' { heavy } else { light };
            paint_h_dashes(window, x, w, cy - t * 0.5, t, 2, color);
            return true;
        }
        '\u{2506}' | '\u{2507}' => {
            let t = if ch == '\u{2507}' { heavy } else { light };
            paint_v_dashes(window, y, h, cx - t * 0.5, t, 3, color);
            return true;
        }
        '\u{250A}' | '\u{250B}' => {
            let t = if ch == '\u{250B}' { heavy } else { light };
            paint_v_dashes(window, y, h, cx - t * 0.5, t, 4, color);
            return true;
        }
        '\u{254E}' | '\u{254F}' => {
            let t = if ch == '\u{254F}' { heavy } else { light };
            paint_v_dashes(window, y, h, cx - t * 0.5, t, 2, color);
            return true;
        }
        // Rounded corners
        '\u{256D}' | '\u{256E}' | '\u{256F}' | '\u{2570}' => {
            let r = w.min(h) * 0.45;
            let mut b = PathBuilder::stroke(px(light));
            match ch {
                '\u{256D}' => {
                    // ╭
                    b.move_to(point(px(cx), px(y + h)));
                    b.line_to(point(px(cx), px(cy + r)));
                    b.curve_to(point(px(cx + r), px(cy)), point(px(cx), px(cy)));
                    b.line_to(point(px(x + w), px(cy)));
                }
                '\u{256E}' => {
                    // ╮
                    b.move_to(point(px(x), px(cy)));
                    b.line_to(point(px(cx - r), px(cy)));
                    b.curve_to(point(px(cx), px(cy + r)), point(px(cx), px(cy)));
                    b.line_to(point(px(cx), px(y + h)));
                }
                '\u{256F}' => {
                    // ╯
                    b.move_to(point(px(cx), px(y)));
                    b.line_to(point(px(cx), px(cy - r)));
                    b.curve_to(point(px(cx - r), px(cy)), point(px(cx), px(cy)));
                    b.line_to(point(px(x), px(cy)));
                }
                '\u{2570}' => {
                    // ╰
                    b.move_to(point(px(cx), px(y)));
                    b.line_to(point(px(cx), px(cy - r)));
                    b.curve_to(point(px(cx + r), px(cy)), point(px(cx), px(cy)));
                    b.line_to(point(px(x + w), px(cy)));
                }
                _ => unreachable!(),
            }
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
            return true;
        }
        // Diagonals
        '\u{2571}' => {
            line_path(window, point(px(x + w), px(y)), point(px(x), px(y + h)), light, color);
            return true;
        }
        '\u{2572}' => {
            line_path(window, point(px(x), px(y)), point(px(x + w), px(y + h)), light, color);
            return true;
        }
        '\u{2573}' => {
            line_path(window, point(px(x + w), px(y)), point(px(x), px(y + h)), light, color);
            line_path(window, point(px(x), px(y)), point(px(x + w), px(y + h)), light, color);
            return true;
        }
        _ => {}
    }

    // Standard arms: (left, right, up, down)
    let Some((l, r, u, d)) = box_arms(ch) else {
        return false;
    };

    let thick = |k: Line| match k {
        Line::None => 0.0,
        Line::Light => light,
        Line::Heavy => heavy,
        Line::Double => light,
    };

    let mid_v = thick(u).max(thick(d));
    let mid_h = thick(l).max(thick(r));

    let double_v = u == Line::Double || d == Line::Double;
    let double_h = l == Line::Double || r == Line::Double;
    let off = (gap + light) * 0.5;

    // Horizontal arms
    if l != Line::None {
        let end_x = if double_v {
            if u == Line::None && d == Line::None {
                cx
            } else {
                cx + off + light * 0.5
            }
        } else {
            cx + mid_v * 0.5
        };
        if l == Line::Double {
            let x_end = if u == Line::Double || d == Line::Double {
                cx - off + light * 0.5
            } else {
                cx + mid_v * 0.5
            };
            rect(window, x, cy - off - light * 0.5, x_end - x, light, color);
            rect(window, x, cy + off - light * 0.5, x_end - x, light, color);
        } else {
            let t = thick(l);
            rect(window, x, cy - t * 0.5, end_x - x, t, color);
        }
    }
    if r != Line::None {
        let start_x = if double_v {
            cx - off - light * 0.5
        } else {
            cx - mid_v * 0.5
        };
        if r == Line::Double {
            let x_start = if u == Line::Double || d == Line::Double {
                cx + off - light * 0.5
            } else {
                cx - mid_v * 0.5
            };
            rect(window, x_start, cy - off - light * 0.5, x + w - x_start, light, color);
            rect(window, x_start, cy + off - light * 0.5, x + w - x_start, light, color);
        } else {
            let t = thick(r);
            rect(window, start_x, cy - t * 0.5, x + w - start_x, t, color);
        }
    }

    // Vertical arms
    if u != Line::None {
        let end_y = if double_h {
            cy + off + light * 0.5
        } else {
            cy + mid_h * 0.5
        };
        if u == Line::Double {
            let y_end = if l == Line::Double || r == Line::Double {
                cy - off + light * 0.5
            } else {
                cy + mid_h * 0.5
            };
            rect(window, cx - off - light * 0.5, y, light, y_end - y, color);
            rect(window, cx + off - light * 0.5, y, light, y_end - y, color);
        } else {
            let t = thick(u);
            rect(window, cx - t * 0.5, y, t, end_y - y, color);
        }
    }
    if d != Line::None {
        let start_y = if double_h {
            cy - off - light * 0.5
        } else {
            cy - mid_h * 0.5
        };
        if d == Line::Double {
            let y_start = if l == Line::Double || r == Line::Double {
                cy + off - light * 0.5
            } else {
                cy - mid_h * 0.5
            };
            rect(window, cx - off - light * 0.5, y_start, light, y + h - y_start, color);
            rect(window, cx + off - light * 0.5, y_start, light, y + h - y_start, color);
        } else {
            let t = thick(d);
            rect(window, cx - t * 0.5, start_y, t, y + h - start_y, color);
        }
    }

    // Close inner double-line corners cleanly for crosses/tees where perpendicular is single.
    if l == Line::Double && r == Line::Double && (u == Line::Double || d == Line::Double) {
        if u == Line::Double && d != Line::Double {
            // ╩: bridge outer bottom edge if needed
            rect(window, cx - off - light * 0.5, cy + off - light * 0.5, off * 2.0 + light, light, color);
        } else if d == Line::Double && u != Line::Double {
            rect(window, cx - off - light * 0.5, cy - off - light * 0.5, off * 2.0 + light, light, color);
        }
    }

    true
}

fn paint_h_dashes(
    window: &mut Window,
    x: f32,
    w: f32,
    y: f32,
    t: f32,
    count: usize,
    color: Hsla,
) {
    let step = w / count as f32;
    let dash = step * 0.62;
    let pad = (step - dash) * 0.5;
    for i in 0..count {
        rect(window, x + i as f32 * step + pad, y, dash, t, color);
    }
}

fn paint_v_dashes(
    window: &mut Window,
    y: f32,
    h: f32,
    x: f32,
    t: f32,
    count: usize,
    color: Hsla,
) {
    let step = h / count as f32;
    let dash = step * 0.62;
    let pad = (step - dash) * 0.5;
    for i in 0..count {
        rect(window, x, y + i as f32 * step + pad, t, dash, color);
    }
}

fn box_arms(ch: char) -> Option<(Line, Line, Line, Line)> {
    use Line::{Double as D, Heavy as H, Light as L, None as N};
    Some(match ch {
        '\u{2500}' => (L, L, N, N),
        '\u{2501}' => (H, H, N, N),
        '\u{2502}' => (N, N, L, L),
        '\u{2503}' => (N, N, H, H),

        '\u{250C}' => (N, L, N, L),
        '\u{250D}' => (N, H, N, L),
        '\u{250E}' => (N, L, N, H),
        '\u{250F}' => (N, H, N, H),

        '\u{2510}' => (L, N, N, L),
        '\u{2511}' => (H, N, N, L),
        '\u{2512}' => (L, N, N, H),
        '\u{2513}' => (H, N, N, H),

        '\u{2514}' => (N, L, L, N),
        '\u{2515}' => (N, H, L, N),
        '\u{2516}' => (N, L, H, N),
        '\u{2517}' => (N, H, H, N),

        '\u{2518}' => (L, N, L, N),
        '\u{2519}' => (H, N, L, N),
        '\u{251A}' => (L, N, H, N),
        '\u{251B}' => (H, N, H, N),

        '\u{251C}' => (N, L, L, L),
        '\u{251D}' => (N, H, L, L),
        '\u{251E}' => (N, L, H, L),
        '\u{251F}' => (N, L, L, H),
        '\u{2520}' => (N, L, H, H),
        '\u{2521}' => (N, H, H, L),
        '\u{2522}' => (N, H, L, H),
        '\u{2523}' => (N, H, H, H),

        '\u{2524}' => (L, N, L, L),
        '\u{2525}' => (H, N, L, L),
        '\u{2526}' => (L, N, H, L),
        '\u{2527}' => (L, N, L, H),
        '\u{2528}' => (L, N, H, H),
        '\u{2529}' => (H, N, H, L),
        '\u{252A}' => (H, N, L, H),
        '\u{252B}' => (H, N, H, H),

        '\u{252C}' => (L, L, N, L),
        '\u{252D}' => (H, L, N, L),
        '\u{252E}' => (L, H, N, L),
        '\u{252F}' => (H, H, N, L),
        '\u{2530}' => (L, L, N, H),
        '\u{2531}' => (H, L, N, H),
        '\u{2532}' => (L, H, N, H),
        '\u{2533}' => (H, H, N, H),

        '\u{2534}' => (L, L, L, N),
        '\u{2535}' => (H, L, L, N),
        '\u{2536}' => (L, H, L, N),
        '\u{2537}' => (H, H, L, N),
        '\u{2538}' => (L, L, H, N),
        '\u{2539}' => (H, L, H, N),
        '\u{253A}' => (L, H, H, N),
        '\u{253B}' => (H, H, H, N),

        '\u{253C}' => (L, L, L, L),
        '\u{253D}' => (H, L, L, L),
        '\u{253E}' => (L, H, L, L),
        '\u{253F}' => (H, H, L, L),
        '\u{2540}' => (L, L, H, L),
        '\u{2541}' => (L, L, L, H),
        '\u{2542}' => (L, L, H, H),
        '\u{2543}' => (H, L, H, L),
        '\u{2544}' => (L, H, H, L),
        '\u{2545}' => (H, L, L, H),
        '\u{2546}' => (L, H, L, H),
        '\u{2547}' => (H, H, H, L),
        '\u{2548}' => (H, H, L, H),
        '\u{2549}' => (H, L, H, H),
        '\u{254A}' => (L, H, H, H),
        '\u{254B}' => (H, H, H, H),

        '\u{2550}' => (D, D, N, N),
        '\u{2551}' => (N, N, D, D),
        '\u{2552}' => (N, D, N, L),
        '\u{2553}' => (N, L, N, D),
        '\u{2554}' => (N, D, N, D),
        '\u{2555}' => (D, N, N, L),
        '\u{2556}' => (L, N, N, D),
        '\u{2557}' => (D, N, N, D),
        '\u{2558}' => (N, D, L, N),
        '\u{2559}' => (N, L, D, N),
        '\u{255A}' => (N, D, D, N),
        '\u{255B}' => (D, N, L, N),
        '\u{255C}' => (L, N, D, N),
        '\u{255D}' => (D, N, D, N),

        '\u{255E}' => (N, D, L, L),
        '\u{255F}' => (N, L, D, D),
        '\u{2560}' => (N, D, D, D),
        '\u{2561}' => (D, N, L, L),
        '\u{2562}' => (L, N, D, D),
        '\u{2563}' => (D, N, D, D),
        '\u{2564}' => (D, D, N, L),
        '\u{2565}' => (L, L, N, D),
        '\u{2566}' => (D, D, N, D),
        '\u{2567}' => (D, D, L, N),
        '\u{2568}' => (L, L, D, N),
        '\u{2569}' => (D, D, D, N),
        '\u{256A}' => (D, D, L, L),
        '\u{256B}' => (L, L, D, D),
        '\u{256C}' => (D, D, D, D),

        '\u{2574}' => (L, N, N, N),
        '\u{2575}' => (N, N, L, N),
        '\u{2576}' => (N, L, N, N),
        '\u{2577}' => (N, N, N, L),
        '\u{2578}' => (H, N, N, N),
        '\u{2579}' => (N, N, H, N),
        '\u{257A}' => (N, H, N, N),
        '\u{257B}' => (N, N, N, H),
        '\u{257C}' => (L, H, N, N),
        '\u{257D}' => (N, N, L, H),
        '\u{257E}' => (H, L, N, N),
        '\u{257F}' => (N, N, H, L),
        _ => return None,
    })
}
