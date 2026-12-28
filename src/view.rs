use std::panic;
use std::sync::Arc;
use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::Side;
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape as TermCursorShape};
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, Corners, Edges, ElementId,
    FocusHandle, Focusable, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight,
    GlobalElementId, Hsla, InspectorElementId, InteractiveElement, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels,
    Point, Render, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement,
    StrikethroughStyle, Styled, Task, TextAlign, TextRun, UnderlineStyle, Window,
    WindowBackgroundAppearance, div, fill, point, px, rgba, size,
};

use crate::config::{BlurMode, Config, CursorShape, Rgb, ScrollbarVisibility, TabBarVisibility};
use crate::glyphs;
use crate::layout::{LayoutKind, PaneRect, compute_layout};
use crate::terminal::{TerminalBackend, resolve_color};

const INTEGRATED_BAR_HEIGHT: f32 = 28.0;
const TAB_BAR_HEIGHT: f32 = 26.0;

#[inline]
fn rgb_to_hsla(c: Rgb, alpha: f32) -> Hsla {
    rgba(c.to_rgba_u32(alpha)).into()
}

/// Applies window background appearance + native OS blur/acrylic/kawase vibrancy.
pub fn apply_window_backdrop(window: &Window, config: &Config) {
    let opacity = config.background_opacity;

    #[cfg(target_os = "windows")]
    {
        let bg = config.colors.background;
        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        match config.blur_mode {
            BlurMode::None => {
                let _ = window_vibrancy::clear_acrylic(window);
                let _ = window_vibrancy::clear_blur(window);
                let appearance = if opacity < 0.999 {
                    WindowBackgroundAppearance::Transparent
                } else {
                    WindowBackgroundAppearance::Opaque
                };
                window.set_background_appearance(appearance);
            }
            BlurMode::Acrylic => {
                // Keep GPUI in `Blurred` mode (avoiding `Transparent` / state 2, which suppresses
                // DWM backdrop on Windows 11) and layer `apply_acrylic` (`DWMSBT_TRANSIENTWINDOW`).
                window.set_background_appearance(WindowBackgroundAppearance::Blurred);
                let _ = window_vibrancy::apply_acrylic(window, Some((bg.r, bg.g, bg.b, alpha)));
            }
            BlurMode::Kawase => {
                // Clear any DWM system backdrop and use GPUI's `Blurred` (state 4, untinted
                // ACCENT_ENABLE_ACRYLICBLURBEHIND with (0,0,0,1)) for smooth backdrop blur.
                let _ = window_vibrancy::clear_acrylic(window);
                window.set_background_appearance(WindowBackgroundAppearance::Blurred);
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let appearance = match (config.blur_mode, opacity < 0.999) {
            (BlurMode::Acrylic, _) | (BlurMode::Kawase, _) => WindowBackgroundAppearance::Blurred,
            (BlurMode::None, true) => WindowBackgroundAppearance::Transparent,
            (BlurMode::None, false) => WindowBackgroundAppearance::Opaque,
        };
        window.set_background_appearance(appearance);

        #[cfg(target_os = "macos")]
        {
            let _ = window_vibrancy::clear_vibrancy(window);
            match config.blur_mode {
                BlurMode::None => {}
                BlurMode::Acrylic => {
                    let _ = window_vibrancy::apply_vibrancy(
                        window,
                        window_vibrancy::NSVisualEffectMaterial::HudWindow,
                        None,
                        None,
                    );
                }
                BlurMode::Kawase => {
                    let _ = window_vibrancy::apply_vibrancy(
                        window,
                        window_vibrancy::NSVisualEffectMaterial::UnderWindowBackground,
                        None,
                        None,
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CellMetrics {
    width: f32,
    height: f32,
}

/// Resolves a requested font family against the installed system fonts.
/// Falls back cleanly through common monospace fonts if missing or set to `"monospace"`.
fn resolve_installed_font(requested: &str, installed: &[String]) -> String {
    if !requested.is_empty()
        && !requested.eq_ignore_ascii_case("monospace")
        && let Some(found) = installed
            .iter()
            .find(|name| name.eq_ignore_ascii_case(requested))
    {
        return found.clone();
    }

    #[cfg(target_os = "windows")]
    const FALLBACKS: &[&str] = &[
        "Cascadia Mono",
        "Cascadia Code",
        "Consolas",
        "JetBrains Mono",
        "Fira Code",
        "Source Code Pro",
        "Lucida Console",
        "Courier New",
    ];
    #[cfg(target_os = "macos")]
    const FALLBACKS: &[&str] = &[
        "SF Mono",
        "Menlo",
        "Monaco",
        "JetBrains Mono",
        "Fira Code",
        "Courier New",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    const FALLBACKS: &[&str] = &[
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Noto Sans Mono",
        "Ubuntu Mono",
        "JetBrains Mono",
        "Fira Code",
        "monospace",
    ];

    for candidate in FALLBACKS {
        if let Some(found) = installed
            .iter()
            .find(|name| name.eq_ignore_ascii_case(candidate))
        {
            return found.clone();
        }
    }

    if let Some(mono) = installed
        .iter()
        .find(|n| n.to_ascii_lowercase().contains("mono"))
    {
        return mono.clone();
    }
    installed
        .first()
        .cloned()
        .unwrap_or_else(|| "monospace".to_string())
}

fn validate_config_fonts(config: &mut Config, window: &Window) {
    let installed = window.text_system().all_font_names();
    if installed.is_empty() {
        return;
    }
    let resolved = resolve_installed_font(&config.font_family, &installed);
    if !resolved.eq_ignore_ascii_case(&config.font_family)
        && !config.font_family.eq_ignore_ascii_case("monospace")
    {
        eprintln!(
            "derianlokotty: font '{}' not found on system, falling back to '{}'",
            config.font_family, resolved
        );
    }
    config.font_family = resolved;

    for slot in [
        &mut config.bold_font_family,
        &mut config.italic_font_family,
        &mut config.bold_italic_font_family,
    ] {
        if let Some(name) = slot.as_deref()
            && !installed.iter().any(|n| n.eq_ignore_ascii_case(name))
        {
            *slot = None;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ScrollbarGeometry {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    history_len: usize,
}

struct Pane {
    id: u64,
    backend: Arc<TerminalBackend>,
    title: Option<String>,
    last_outer_bounds: Bounds<Pixels>,
    last_grid_bounds: Bounds<Pixels>,
    last_scrollbar: Option<ScrollbarGeometry>,
    scrollbar_hovered: bool,
    scrollbar_dragging: bool,
    scrollbar_drag_grab_y: f32,
    last_mouse_cell: Option<(usize, usize)>,
    scroll_accum_px: f32,
    _pty_task: Task<()>,
}

impl Pane {
    fn grid_cell_from_pos(&self, pos: Point<Pixels>, metrics: CellMetrics) -> (usize, usize, Side) {
        let bx = f32::from(self.last_grid_bounds.origin.x);
        let by = f32::from(self.last_grid_bounds.origin.y);
        let rel_x = (f32::from(pos.x) - bx).max(0.0);
        let rel_y = (f32::from(pos.y) - by).max(0.0);
        let col = (rel_x / metrics.width) as usize;
        let row = (rel_y / metrics.height) as usize;
        let frac = (rel_x % metrics.width) / metrics.width;
        let side = if frac >= 0.5 { Side::Right } else { Side::Left };
        (col, row, side)
    }

    fn hit_scrollbar(&self, pos: Point<Pixels>) -> bool {
        if let Some(sb) = self.last_scrollbar {
            let x = f32::from(pos.x);
            let tx = f32::from(sb.track.origin.x) - 4.0;
            let ty = f32::from(sb.track.origin.y);
            let th = f32::from(sb.track.size.height);
            return x >= tx
                && x <= tx + f32::from(sb.track.size.width) + 6.0
                && f32::from(pos.y) >= ty
                && f32::from(pos.y) <= ty + th;
        }
        false
    }

    fn update_scroll_from_thumb_y(&self, mouse_y: f32) {
        let Some(sb) = self.last_scrollbar else {
            return;
        };
        if sb.history_len == 0 {
            return;
        }
        let track_y = f32::from(sb.track.origin.y);
        let track_h = f32::from(sb.track.size.height);
        let thumb_h = f32::from(sb.thumb.size.height);
        let scrollable_px = (track_h - thumb_h).max(1.0);
        let new_thumb_top =
            (mouse_y - self.scrollbar_drag_grab_y - track_y).clamp(0.0, scrollable_px);
        let frac_from_top = new_thumb_top / scrollable_px;
        let offset = ((1.0 - frac_from_top) * sb.history_len as f32).round() as usize;
        self.backend.scroll_to_offset(offset);
    }

    fn scrollbar_geometry(&self, area: Bounds<Pixels>, config: &Config) -> Option<ScrollbarGeometry> {
        let (history_len, display_offset, screen_lines) = self.backend.scroll_info();
        let show = match config.scrollbar {
            ScrollbarVisibility::Never => false,
            ScrollbarVisibility::Always => true,
            ScrollbarVisibility::Auto => {
                history_len > 0
                    && (self.scrollbar_hovered || self.scrollbar_dragging || display_offset > 0)
            }
        };
        if !show {
            return None;
        }
        let sb_w = config.scrollbar_width;
        let track_x = f32::from(area.origin.x) + f32::from(area.size.width) - sb_w - 2.0;
        let track_y = f32::from(area.origin.y) + 2.0;
        let track_h = (f32::from(area.size.height) - 4.0).max(16.0);

        let total = (history_len + screen_lines).max(1) as f32;
        let visible_frac = (screen_lines as f32 / total).clamp(0.05, 1.0);
        let thumb_h = (track_h * visible_frac).max(20.0).min(track_h);
        let scrollable_px = (track_h - thumb_h).max(0.0);
        let pos_frac = if history_len == 0 {
            1.0
        } else {
            1.0 - (display_offset as f32 / history_len as f32).clamp(0.0, 1.0)
        };
        let thumb_y = track_y + scrollable_px * pos_frac;

        Some(ScrollbarGeometry {
            track: Bounds::new(point(px(track_x), px(track_y)), size(px(sb_w), px(track_h))),
            thumb: Bounds::new(point(px(track_x), px(thumb_y)), size(px(sb_w), px(thumb_h))),
            history_len,
        })
    }

    fn send_mouse_report(&self, button: u8, col: usize, row: usize, press: bool, mode: TermMode) {
        if mode.contains(TermMode::SGR_MOUSE) {
            let ch = if press { 'M' } else { 'm' };
            self.backend
                .write_str(&format!("\x1b[<{button};{};{}{ch}", col + 1, row + 1));
        }
    }
}

struct Tab {
    panes: Vec<Pane>,
    active_pane: usize,
    layout_idx: usize,
    bias: f32,
    zoomed: bool,
}

impl Tab {
    fn active_layout(&self, config: &Config) -> LayoutKind {
        if self.zoomed {
            return LayoutKind::Stack;
        }
        let layouts = &config.enabled_layouts;
        if layouts.is_empty() {
            LayoutKind::Tall
        } else {
            layouts[self.layout_idx % layouts.len()]
        }
    }

    fn display_title(&self, fallback: &str) -> String {
        self.panes
            .get(self.active_pane)
            .and_then(|p| p.title.as_deref())
            .filter(|t| !t.is_empty())
            .unwrap_or(fallback)
            .to_string()
    }
}

#[derive(Clone)]
struct PaintPaneSnapshot {
    backend: Arc<TerminalBackend>,
    outer_bounds: Bounds<Pixels>,
    inner_bounds: Bounds<Pixels>,
    is_active: bool,
    draw_border: bool,
    scrollbar: Option<ScrollbarGeometry>,
    scrollbar_hovered: bool,
    scrollbar_dragging: bool,
}

pub struct TerminalView {
    config: Config,
    base_font_size: f32,
    tabs: Vec<Tab>,
    active_tab: usize,
    next_pane_id: u64,
    focus_handle: FocusHandle,
    cursor_visible: bool,
    selecting_pane: Option<u64>,
    dragging_scrollbar_pane: Option<u64>,
    metrics: CellMetrics,
    _blink_task: Task<()>,
    _reload_task: Task<()>,
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalView {
    pub fn new(
        mut config: Config,
        initial_backend: Arc<TerminalBackend>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        validate_config_fonts(&mut config, window);
        let base_font_size = config.font_size;

        apply_window_backdrop(window, &config);
        window.set_window_title(&config.title);

        let first_pane = Self::make_pane(1, initial_backend, window, cx);
        let first_tab = Tab {
            panes: vec![first_pane],
            active_pane: 0,
            layout_idx: 0,
            bias: 0.5,
            zoomed: false,
        };

        let blink_task = Self::spawn_blink_task(config.cursor_blink_interval, window, cx);
        let reload_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let res = this.update_in(cx, |view, window, cx| {
                    if view.config.has_changed() {
                        view.reload_config(window, cx);
                    }
                });
                if res.is_err() {
                    break;
                }
            }
        });

        Self {
            config,
            base_font_size,
            tabs: vec![first_tab],
            active_tab: 0,
            next_pane_id: 2,
            focus_handle,
            cursor_visible: true,
            selecting_pane: None,
            dragging_scrollbar_pane: None,
            metrics: CellMetrics {
                width: 8.0,
                height: 16.0,
            },
            _blink_task: blink_task,
            _reload_task: reload_task,
        }
    }

    fn make_pane(
        pane_id: u64,
        backend: Arc<TerminalBackend>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pane {
        let rx = backend.wakeup_rx.clone();
        let backend_w = backend.clone();
        let pty_task = cx.spawn_in(window, async move |this, cx| {
            while rx.recv().await.is_ok() {
                while rx.try_recv().is_ok() {}
                let should_close = backend_w.has_exit();
                let title_update = backend_w.take_title_update();
                let res = this.update_in(cx, |view, window, cx| {
                    if let Some(opt_title) = title_update {
                        view.update_pane_title(pane_id, opt_title, window);
                    }
                    if should_close {
                        view.close_pane_by_id(pane_id, window, cx);
                        return;
                    }
                    view.cursor_visible = true;
                    cx.notify();
                });
                if res.is_err() || should_close {
                    break;
                }
            }
        });

        Pane {
            id: pane_id,
            backend,
            title: None,
            last_outer_bounds: Bounds::default(),
            last_grid_bounds: Bounds::default(),
            last_scrollbar: None,
            scrollbar_hovered: false,
            scrollbar_dragging: false,
            scrollbar_drag_grab_y: 0.0,
            last_mouse_cell: None,
            scroll_accum_px: 0.0,
            _pty_task: pty_task,
        }
    }

    fn spawn_blink_task(
        interval_secs: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        if interval_secs <= 0.0 {
            return Task::ready(());
        }
        let dur = Duration::from_secs_f32(interval_secs.clamp(0.15, 3.0));
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(dur).await;
                let res = this.update_in(cx, |view, _window, cx| {
                    view.cursor_visible = !view.cursor_visible;
                    cx.notify();
                });
                if res.is_err() {
                    break;
                }
            }
        })
    }

    fn sync_window_title(&self, window: &mut Window) {
        window.set_window_title(&self.config.title);
    }

    fn update_pane_title(&mut self, pane_id: u64, title: Option<String>, window: &mut Window) {
        for (ti, tab) in self.tabs.iter_mut().enumerate() {
            for (pi, pane) in tab.panes.iter_mut().enumerate() {
                if pane.id == pane_id {
                    pane.title = title;
                    if ti == self.active_tab && pi == tab.active_pane {
                        self.sync_window_title(window);
                    }
                    return;
                }
            }
        }
    }

    fn new_pane_in_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(backend) = TerminalBackend::spawn(&self.config) else {
            return;
        };
        let pane_id = self.next_pane_id;
        self.next_pane_id += 1;
        let pane = Self::make_pane(pane_id, Arc::new(backend), window, cx);
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.zoomed = false;
            tab.panes.push(pane);
            tab.active_pane = tab.panes.len() - 1;
        }
        self.cursor_visible = true;
        self.sync_window_title(window);
        cx.notify();
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(backend) = TerminalBackend::spawn(&self.config) else {
            return;
        };
        let pane_id = self.next_pane_id;
        self.next_pane_id += 1;
        let pane = Self::make_pane(pane_id, Arc::new(backend), window, cx);
        self.tabs.push(Tab {
            panes: vec![pane],
            active_pane: 0,
            layout_idx: 0,
            bias: 0.5,
            zoomed: false,
        });
        self.active_tab = self.tabs.len() - 1;
        self.cursor_visible = true;
        self.sync_window_title(window);
        cx.notify();
    }

    fn close_active_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane_id) = self.active_pane().map(|p| p.id) else {
            window.remove_window();
            return;
        };
        self.close_pane_by_id(pane_id, window, cx);
    }

    fn close_pane_by_id(&mut self, pane_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selecting_pane == Some(pane_id) {
            self.selecting_pane = None;
        }
        if self.dragging_scrollbar_pane == Some(pane_id) {
            self.dragging_scrollbar_pane = None;
        }

        let mut removed_tab_idx = None;
        for (ti, tab) in self.tabs.iter_mut().enumerate() {
            if let Some(pi) = tab.panes.iter().position(|p| p.id == pane_id) {
                tab.panes.remove(pi);
                if tab.panes.is_empty() {
                    removed_tab_idx = Some(ti);
                } else if tab.active_pane >= tab.panes.len() {
                    tab.active_pane = tab.panes.len() - 1;
                }
                break;
            }
        }
        if let Some(ti) = removed_tab_idx {
            self.tabs.remove(ti);
            if self.tabs.is_empty() {
                window.remove_window();
                return;
            }
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
        }
        self.sync_window_title(window);
        cx.notify();
    }

    fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            window.remove_window();
            return;
        }
        self.selecting_pane = None;
        self.dragging_scrollbar_pane = None;
        self.tabs.remove(self.active_tab);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.sync_window_title(window);
        cx.notify();
    }

    fn focus_pane_in_direction(
        &mut self,
        dx: f32,
        dy: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        if tab.panes.len() <= 1 || tab.zoomed {
            return;
        }
        let active_idx = tab.active_pane;
        let Some(active) = tab.panes.get(active_idx) else {
            return;
        };
        let a = active.last_outer_bounds;
        let ax1 = f32::from(a.origin.x);
        let ay1 = f32::from(a.origin.y);
        let ax2 = ax1 + f32::from(a.size.width);
        let ay2 = ay1 + f32::from(a.size.height);
        let acx = (ax1 + ax2) * 0.5;
        let acy = (ay1 + ay2) * 0.5;

        let mut best: Option<(bool, f32, usize)> = None;
        for (i, pane) in tab.panes.iter().enumerate() {
            if i == active_idx {
                continue;
            }
            let b = pane.last_outer_bounds;
            if b.size.width <= Pixels::ZERO || b.size.height <= Pixels::ZERO {
                continue;
            }
            let bx1 = f32::from(b.origin.x);
            let by1 = f32::from(b.origin.y);
            let bx2 = bx1 + f32::from(b.size.width);
            let by2 = by1 + f32::from(b.size.height);
            let bcx = (bx1 + bx2) * 0.5;
            let bcy = (by1 + by2) * 0.5;

            let (in_dir, primary, perp, overlaps) = if dx != 0.0 {
                let d = (bcx - acx) * dx;
                let ov = (ay2.min(by2) - ay1.max(by1)) > 1.0;
                (d > 1.0, d, (bcy - acy).abs(), ov)
            } else {
                let d = (bcy - acy) * dy;
                let ov = (ax2.min(bx2) - ax1.max(bx1)) > 1.0;
                (d > 1.0, d, (bcx - acx).abs(), ov)
            };

            if !in_dir {
                continue;
            }
            let score = primary + perp * 2.0;
            let better = match best {
                None => true,
                Some((best_ov, best_score, _)) => {
                    (overlaps && !best_ov) || (overlaps == best_ov && score < best_score)
                }
            };
            if better {
                best = Some((overlaps, score, i));
            }
        }

        if let Some((_, _, target)) = best {
            tab.active_pane = target;
            self.cursor_visible = true;
            self.sync_window_title(window);
            cx.notify();
        }
    }

    fn move_pane(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && tab.panes.len() > 1
        {
            let len = tab.panes.len() as isize;
            let from = tab.active_pane;
            let to = (from as isize + delta).rem_euclid(len) as usize;
            tab.panes.swap(from, to);
            tab.active_pane = to;
            cx.notify();
        }
    }

    fn cycle_layout(&mut self, cx: &mut Context<Self>) {
        let len = self.config.enabled_layouts.len().max(1);
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.zoomed = false;
            tab.layout_idx = (tab.layout_idx + 1) % len;
            cx.notify();
        }
    }

    fn toggle_zoom(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && tab.panes.len() > 1
        {
            tab.zoomed = !tab.zoomed;
            cx.notify();
        }
    }

    fn adjust_bias(&mut self, delta: f32, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.bias = (tab.bias + delta).clamp(0.15, 0.85);
            cx.notify();
        }
    }

    fn cycle_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1 {
            let len = self.tabs.len() as isize;
            self.active_tab = (self.active_tab as isize + delta).rem_euclid(len) as usize;
            self.sync_window_title(window);
            cx.notify();
        }
    }

    fn select_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.tabs.len() && idx != self.active_tab {
            self.active_tab = idx;
            self.sync_window_title(window);
            cx.notify();
        }
    }

    fn active_pane(&self) -> Option<&Pane> {
        let tab = self.tabs.get(self.active_tab)?;
        tab.panes.get(tab.active_pane)
    }

    fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        let tab = self.tabs.get_mut(self.active_tab)?;
        tab.panes.get_mut(tab.active_pane)
    }

    fn pane_at_pos(&self, pos: Point<Pixels>) -> Option<usize> {
        let tab = self.tabs.get(self.active_tab)?;
        for (i, pane) in tab.panes.iter().enumerate() {
            if pane.last_outer_bounds.size.width > Pixels::ZERO
                && pane.last_outer_bounds.size.height > Pixels::ZERO
                && pane.last_outer_bounds.contains(&pos)
            {
                return Some(i);
            }
        }
        None
    }

    fn reload_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut new_cfg = Config::load();
        validate_config_fonts(&mut new_cfg, window);
        self.base_font_size = new_cfg.font_size;
        self.config = new_cfg;
        for tab in &self.tabs {
            for pane in &tab.panes {
                pane.backend.apply_config(&self.config);
            }
        }
        apply_window_backdrop(window, &self.config);
        window.set_window_title(&self.config.title);
        self._blink_task = Self::spawn_blink_task(self.config.cursor_blink_interval, window, cx);
        self.cursor_visible = true;
        cx.notify();
    }

    fn measure_metrics(&mut self, window: &Window) -> CellMetrics {
        let font_size = px(self.config.font_size);
        let font = self.make_font(false, false);
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font);

        const SAMPLE: &str = "MMMMMMMMMM";
        let sample_run = [TextRun {
            len: SAMPLE.len(),
            font,
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let shaped_width = f32::from(
            text_system
                .shape_line(SharedString::from(SAMPLE), font_size, &sample_run, None)
                .width(),
        );
        let advance = if shaped_width > 1.0 {
            shaped_width / 10.0
        } else {
            text_system
                .advance(font_id, font_size, 'M')
                .map(|s| f32::from(s.width))
                .unwrap_or(self.config.font_size * 0.6)
        };

        let ascent = f32::from(text_system.ascent(font_id, font_size));
        let descent = f32::from(text_system.descent(font_id, font_size)).abs();
        let natural_h = (ascent + descent).max(self.config.font_size);

        let cell_w = self.config.cell_width.resolve(advance).max(2.0);
        let cell_h = self.config.line_height.resolve(natural_h).max(4.0).round();

        self.metrics = CellMetrics {
            width: cell_w,
            height: cell_h,
        };
        self.metrics
    }

    fn make_font(&self, bold: bool, italic: bool) -> Font {
        let family = match (bold, italic) {
            (true, true) => self
                .config
                .bold_italic_font_family
                .as_deref()
                .or(self.config.bold_font_family.as_deref())
                .or(self.config.italic_font_family.as_deref())
                .unwrap_or(&self.config.font_family),
            (true, false) => self
                .config
                .bold_font_family
                .as_deref()
                .unwrap_or(&self.config.font_family),
            (false, true) => self
                .config
                .italic_font_family
                .as_deref()
                .unwrap_or(&self.config.font_family),
            (false, false) => &self.config.font_family,
        };

        let weight = if bold {
            FontWeight(self.config.bold_font_weight as f32)
        } else {
            FontWeight(self.config.font_weight as f32)
        };

        let fallbacks = if self.config.color_emoji {
            if let Some(ref ef) = self.config.emoji_font_family {
                Some(FontFallbacks::from_fonts(vec![ef.clone()]))
            } else {
                #[cfg(target_os = "windows")]
                let emoji_fonts = vec!["Segoe UI Emoji".to_string(), "Cascadia Mono".to_string()];
                #[cfg(target_os = "macos")]
                let emoji_fonts = vec!["Apple Color Emoji".to_string(), "Menlo".to_string()];
                #[cfg(not(any(target_os = "windows", target_os = "macos")))]
                let emoji_fonts = vec!["Noto Color Emoji".to_string(), "monospace".to_string()];
                Some(FontFallbacks::from_fonts(emoji_fonts))
            }
        } else {
            None
        };

        Font {
            family: SharedString::from(family.to_string()),
            features: FontFeatures::default(),
            fallbacks,
            weight,
            style: if italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
        }
    }

    fn show_tab_bar(&self) -> bool {
        match self.config.tab_bar {
            TabBarVisibility::Always => true,
            TabBarVisibility::Hidden => false,
            TabBarVisibility::Auto => self.tabs.len() > 1,
        }
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let mods = &ks.modifiers;
        let key_lc = ks.key.to_ascii_lowercase();

        #[cfg(target_os = "macos")]
        let kitty_mod = mods.platform;
        #[cfg(not(target_os = "macos"))]
        let kitty_mod = mods.control && mods.shift;

        // Split bias resize: Ctrl+Shift+Alt+(Arrows or HJKL)
        if mods.control && mods.shift && mods.alt {
            match key_lc.as_str() {
                "left" | "h" => {
                    self.adjust_bias(-0.05, cx);
                    cx.stop_propagation();
                    return;
                }
                "right" | "l" => {
                    self.adjust_bias(0.05, cx);
                    cx.stop_propagation();
                    return;
                }
                "up" | "k" => {
                    self.adjust_bias(-0.05, cx);
                    cx.stop_propagation();
                    return;
                }
                "down" | "j" => {
                    self.adjust_bias(0.05, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        // Tab cycling: Ctrl+Tab (next) / Ctrl+Shift+Tab (prev)
        if mods.control && !mods.alt && key_lc == "tab" {
            self.cycle_tab(if mods.shift { -1 } else { 1 }, window, cx);
            cx.stop_propagation();
            return;
        }

        // Direct tab jump: Ctrl+Alt+1..9 (kitty default)
        if mods.control && mods.alt && !mods.shift && key_lc.len() == 1 {
            let b = key_lc.as_bytes()[0];
            if (b'1'..=b'9').contains(&b) {
                self.select_tab((b - b'1') as usize, window, cx);
                cx.stop_propagation();
                return;
            }
        }

        if kitty_mod && !mods.alt {
            match key_lc.as_str() {
                // Clipboard & reload
                "c" => {
                    if let Some(text) = self.active_pane().and_then(|p| p.backend.selection_text()) {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                        && let Some(pane) = self.active_pane()
                    {
                        pane.backend.paste(&text);
                    }
                    cx.stop_propagation();
                    return;
                }
                "r" => {
                    self.reload_config(window, cx);
                    cx.stop_propagation();
                    return;
                }
                // Kitty multiplexing: windows / panes
                "enter" => {
                    self.new_pane_in_active_tab(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "w" => {
                    self.close_active_pane(window, cx);
                    cx.stop_propagation();
                    return;
                }
                // Directional pane navigation (Vim HJKL + Arrow keys)
                "h" | "left" => {
                    self.focus_pane_in_direction(-1.0, 0.0, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "j" | "down" => {
                    self.focus_pane_in_direction(0.0, 1.0, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "k" | "up" => {
                    self.focus_pane_in_direction(0.0, -1.0, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "l" | "right" => {
                    self.focus_pane_in_direction(1.0, 0.0, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "f" => {
                    self.move_pane(1, cx);
                    cx.stop_propagation();
                    return;
                }
                "b" => {
                    self.move_pane(-1, cx);
                    cx.stop_propagation();
                    return;
                }
                "space" => {
                    self.cycle_layout(cx);
                    cx.stop_propagation();
                    return;
                }
                "z" => {
                    self.toggle_zoom(cx);
                    cx.stop_propagation();
                    return;
                }
                // Kitty multiplexing: tabs
                "t" => {
                    self.new_tab(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "q" => {
                    self.close_active_tab(window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        #[cfg(target_os = "macos")]
        let zoom_mod = mods.platform;
        #[cfg(not(target_os = "macos"))]
        let zoom_mod = mods.control;

        if zoom_mod {
            match ks.key.as_str() {
                "=" | "+" => {
                    self.config.font_size = (self.config.font_size + 1.0).min(72.0);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "-" | "_" => {
                    self.config.font_size = (self.config.font_size - 1.0).max(6.0);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "0" => {
                    self.config.font_size = self.base_font_size;
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        if mods.shift && !mods.control && !mods.alt {
            let page = self
                .active_pane()
                .map(|p| p.backend.scroll_info().2 as i32)
                .unwrap_or(24);
            match key_lc.as_str() {
                "pageup" => {
                    if let Some(pane) = self.active_pane() {
                        pane.backend.scroll_lines((page - 1).max(1));
                    }
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "pagedown" => {
                    if let Some(pane) = self.active_pane() {
                        pane.backend.scroll_lines(-(page - 1).max(1));
                    }
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        let Some(pane) = self.active_pane() else {
            return;
        };
        let mode = pane.backend.mode();
        let bytes = encode_key(event, mode);
        if !bytes.is_empty() {
            pane.backend.scroll_to_offset(0);
            pane.backend.clear_selection();
            pane.backend.write_bytes(bytes);
            self.cursor_visible = true;
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Focus whichever pane was clicked.
        if let Some(idx) = self.pane_at_pos(event.position)
            && let Some(tab) = self.tabs.get_mut(self.active_tab)
            && tab.active_pane != idx
        {
            tab.active_pane = idx;
            self.cursor_visible = true;
            self.sync_window_title(window);
            cx.notify();
        }

        let metrics = self.metrics;
        let Some(pane) = self.active_pane_mut() else {
            return;
        };

        if event.button == MouseButton::Left && pane.hit_scrollbar(event.position)
            && let Some(sb) = pane.last_scrollbar
        {
            let y = f32::from(event.position.y);
            let thumb_y = f32::from(sb.thumb.origin.y);
            let thumb_h = f32::from(sb.thumb.size.height);
            pane.scrollbar_dragging = true;
            if y >= thumb_y && y <= thumb_y + thumb_h {
                pane.scrollbar_drag_grab_y = y - thumb_y;
            } else {
                pane.scrollbar_drag_grab_y = thumb_h * 0.5;
                pane.update_scroll_from_thumb_y(y);
            }
            let pid = pane.id;
            self.dragging_scrollbar_pane = Some(pid);
            cx.notify();
            return;
        }

        let (col, row, side) = pane.grid_cell_from_pos(event.position, metrics);
        let mode = pane.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            let btn = match event.button {
                MouseButton::Left => 0,
                MouseButton::Middle => 1,
                MouseButton::Right => 2,
                _ => return,
            };
            pane.send_mouse_report(btn, col, row, true, mode);
            pane.last_mouse_cell = Some((col, row));
            return;
        }

        match event.button {
            MouseButton::Left => {
                let pt = pane.backend.screen_point_to_grid(col, row);
                let kind = match event.click_count {
                    2 => SelectionType::Semantic,
                    3.. => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                pane.backend.start_selection(pt, side, kind);
                let pid = pane.id;
                self.selecting_pane = Some(pid);
                cx.notify();
            }
            MouseButton::Right => {
                let sel = pane.backend.selection_text();
                let backend = pane.backend.clone();
                if let Some(text) = sel {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    backend.clear_selection();
                    cx.notify();
                } else if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                {
                    backend.paste(&text);
                }
            }
            MouseButton::Middle => {
                let backend = pane.backend.clone();
                if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                {
                    backend.paste(&text);
                }
            }
            _ => {}
        }
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pid) = self.dragging_scrollbar_pane {
            if let Some(tab) = self.tabs.get(self.active_tab)
                && let Some(pane) = tab.panes.iter().find(|p| p.id == pid)
            {
                pane.update_scroll_from_thumb_y(f32::from(event.position.y));
                cx.notify();
            }
            return;
        }

        // Hover tracking for auto scrollbar visibility per pane.
        let sb_w = self.config.scrollbar_width;
        let auto_sb = self.config.scrollbar == ScrollbarVisibility::Auto;
        let mut hover_changed = false;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            for pane in &mut tab.panes {
                let hovered = pane.last_outer_bounds.contains(&event.position)
                    && f32::from(event.position.x)
                        >= f32::from(pane.last_outer_bounds.origin.x)
                            + f32::from(pane.last_outer_bounds.size.width)
                            - (sb_w + 18.0);
                if hovered != pane.scrollbar_hovered {
                    pane.scrollbar_hovered = hovered;
                    hover_changed = true;
                }
            }
        }
        if hover_changed && auto_sb {
            cx.notify();
        }

        let metrics = self.metrics;
        let sel_pid = self.selecting_pane;
        if let Some(pid) = sel_pid
            && event.pressed_button == Some(MouseButton::Left)
            && let Some(tab) = self.tabs.get(self.active_tab)
            && let Some(pane) = tab.panes.iter().find(|p| p.id == pid)
        {
            let (col, row, side) = pane.grid_cell_from_pos(event.position, metrics);
            let pt = pane.backend.screen_point_to_grid(col, row);
            pane.backend.update_selection(pt, side);
            cx.notify();
            return;
        }

        let Some(idx) = self.pane_at_pos(event.position) else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let Some(pane) = tab.panes.get_mut(idx) else {
            return;
        };
        let (col, row, _) = pane.grid_cell_from_pos(event.position, metrics);
        let mode = pane.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && pane.last_mouse_cell != Some((col, row))
        {
            if let Some(btn) = event.pressed_button {
                if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                    let code = match btn {
                        MouseButton::Left => 32,
                        MouseButton::Middle => 33,
                        MouseButton::Right => 34,
                        _ => return,
                    };
                    pane.send_mouse_report(code, col, row, true, mode);
                }
            } else if mode.contains(TermMode::MOUSE_MOTION) {
                pane.send_mouse_report(35, col, row, true, mode);
            }
            pane.last_mouse_cell = Some((col, row));
        }
    }

    fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pid) = self.dragging_scrollbar_pane.take() {
            if let Some(tab) = self.tabs.get_mut(self.active_tab)
                && let Some(pane) = tab.panes.iter_mut().find(|p| p.id == pid)
            {
                pane.scrollbar_dragging = false;
            }
            cx.notify();
            return;
        }

        if self.selecting_pane.take().is_some() {
            cx.notify();
            return;
        }

        let metrics = self.metrics;
        let Some(pane) = self.active_pane() else {
            return;
        };
        let (col, row, _) = pane.grid_cell_from_pos(event.position, metrics);
        let mode = pane.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            let btn = match event.button {
                MouseButton::Left => 0,
                MouseButton::Middle => 1,
                MouseButton::Right => 2,
                _ => return,
            };
            pane.send_mouse_report(btn, col, row, false, mode);
        }
    }

    fn handle_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let metrics = self.metrics;
        let target_idx = self
            .pane_at_pos(event.position)
            .unwrap_or_else(|| self.tabs.get(self.active_tab).map_or(0, |t| t.active_pane));
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let Some(pane) = tab.panes.get_mut(target_idx) else {
            return;
        };

        let lines = match event.delta {
            ScrollDelta::Lines(p) => (p.y * 3.0).round() as i32,
            ScrollDelta::Pixels(p) => {
                pane.scroll_accum_px += f32::from(p.y);
                let step = (metrics.height * 0.85).max(8.0);
                let n = (pane.scroll_accum_px / step) as i32;
                pane.scroll_accum_px -= n as f32 * step;
                n
            }
        };
        if lines == 0 {
            return;
        }

        let mode = pane.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            let (col, row, _) = pane.grid_cell_from_pos(event.position, metrics);
            let btn = if lines > 0 { 64 } else { 65 };
            for _ in 0..lines.abs().min(6) {
                pane.send_mouse_report(btn, col, row, true, mode);
            }
        } else {
            let changed = pane.backend.scroll_lines(lines);
            if !changed {
                pane.scroll_accum_px = 0.0;
            }
            cx.notify();
        }
    }

    fn render_integrated_titlebar(&self, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let bg = rgb_to_hsla(
            self.config.colors.background,
            (self.config.background_opacity * 0.92).clamp(0.0, 1.0),
        );
        let fg = rgb_to_hsla(self.config.colors.foreground, 0.82);
        let hover_bg = rgb_to_hsla(self.config.colors.ansi[0], 0.55);
        let close_hover = rgb_to_hsla(self.config.colors.ansi[1], 0.85);
        let title = self.config.title.clone();

        div()
            .h(px(INTEGRATED_BAR_HEIGHT))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(bg)
            .text_color(fg)
            .text_xs()
            .pl(px(12.0))
            .on_mouse_down(MouseButton::Left, |_ev, window, _cx| {
                window.start_window_move();
            })
            .child(div().truncate().child(title))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .h_full()
                    .child(
                        div()
                            .id("win-min")
                            .w(px(38.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(MouseButton::Left, |_ev, _w, cx| cx.stop_propagation())
                            .on_click(|_ev, window, _cx| window.minimize_window())
                            .child("─"),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(38.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(MouseButton::Left, |_ev, _w, cx| cx.stop_propagation())
                            .on_click(|_ev, window, _cx| window.zoom_window())
                            .child("□"),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(38.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(close_hover).text_color(gpui::white()))
                            .on_mouse_down(MouseButton::Left, |_ev, _w, cx| cx.stop_propagation())
                            .on_click(cx.listener(|_this, _ev, window, _cx| {
                                window.remove_window();
                            }))
                            .child("×"),
                    ),
            )
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let bar_bg = rgb_to_hsla(
            self.config.colors.background,
            (self.config.background_opacity * 0.96).clamp(0.0, 1.0),
        );
        let active_bg = rgb_to_hsla(self.config.active_border_color, 0.22);
        let hover_bg = rgb_to_hsla(self.config.colors.foreground, 0.10);
        let fg_active = rgb_to_hsla(self.config.colors.foreground, 1.0);
        let fg_dim = rgb_to_hsla(self.config.colors.foreground, 0.55);
        let border_col = rgb_to_hsla(self.config.inactive_border_color, 0.65);

        let mut tabs_row = div().flex().flex_row().h_full().items_center().gap(px(2.0));
        for (i, tab) in self.tabs.iter().enumerate() {
            let is_active = i == self.active_tab;
            let raw_title = tab.display_title(&self.config.title);
            let label = format!(" {} {} ", i + 1, raw_title);
            let count_badge = if tab.panes.len() > 1 {
                format!("[{}]", tab.panes.len())
            } else {
                String::new()
            };
            let item = div()
                .id(ElementId::Name(format!("tab-{i}").into()))
                .h_full()
                .px(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .bg(if is_active {
                    active_bg
                } else {
                    gpui::transparent_black()
                })
                .text_color(if is_active { fg_active } else { fg_dim })
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _ev, window, cx| {
                    this.select_tab(i, window, cx);
                }))
                .child(div().max_w(px(160.0)).truncate().child(label))
                .child(div().text_xs().text_color(fg_dim).child(count_badge));
            tabs_row = tabs_row.child(item);
        }

        let new_tab_btn = div()
            .id("tab-new")
            .h_full()
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_center()
            .text_color(fg_dim)
            .hover(move |s| s.bg(hover_bg).text_color(fg_active))
            .on_click(cx.listener(|this, _ev, window, cx| {
                this.new_tab(window, cx);
            }))
            .child("+");

        let layout_label = self
            .tabs
            .get(self.active_tab)
            .map(|t| {
                let kind = t.active_layout(&self.config);
                if t.zoomed {
                    format!(" {}* ", kind.name())
                } else {
                    format!(" {} ", kind.name())
                }
            })
            .unwrap_or_default();

        let layout_btn = div()
            .id("tab-layout")
            .h_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .text_color(fg_dim)
            .hover(move |s| s.bg(hover_bg).text_color(fg_active))
            .on_click(cx.listener(|this, _ev, _w, cx| {
                this.cycle_layout(cx);
            }))
            .child(layout_label);

        div()
            .h(px(TAB_BAR_HEIGHT))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(bar_bg)
            .border_b_1()
            .border_color(border_col)
            .text_xs()
            .child(div().flex().flex_row().h_full().child(tabs_row).child(new_tab_btn))
            .child(layout_btn)
    }

    #[allow(clippy::type_complexity)]
    fn paint_snapshot(
        &self,
    ) -> (Config, Vec<PaintPaneSnapshot>, Font, Font, Font, Font) {
        let mut panes_out = Vec::new();
        if let Some(tab) = self.tabs.get(self.active_tab) {
            let draw_border = tab.panes.len() > 1 && !tab.zoomed && self.config.window_border_width > 0.0;
            let border = if draw_border {
                self.config.window_border_width
            } else {
                0.0
            };
            for (i, pane) in tab.panes.iter().enumerate() {
                if pane.last_outer_bounds.size.width <= Pixels::ZERO
                    || pane.last_outer_bounds.size.height <= Pixels::ZERO
                {
                    continue;
                }
                let inner = Bounds::new(
                    point(
                        pane.last_outer_bounds.origin.x + px(border),
                        pane.last_outer_bounds.origin.y + px(border),
                    ),
                    size(
                        (pane.last_outer_bounds.size.width - px(border * 2.0)).max(Pixels::ZERO),
                        (pane.last_outer_bounds.size.height - px(border * 2.0)).max(Pixels::ZERO),
                    ),
                );
                panes_out.push(PaintPaneSnapshot {
                    backend: pane.backend.clone(),
                    outer_bounds: pane.last_outer_bounds,
                    inner_bounds: inner,
                    is_active: i == tab.active_pane,
                    draw_border,
                    scrollbar: pane.last_scrollbar,
                    scrollbar_hovered: pane.scrollbar_hovered,
                    scrollbar_dragging: pane.scrollbar_dragging,
                });
            }
        }
        (
            self.config.clone(),
            panes_out,
            self.make_font(false, false),
            self.make_font(true, false),
            self.make_font(false, true),
            self.make_font(true, true),
        )
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let view_entity = cx.entity();
        let has_integrated = self.config.window_decorations.has_integrated_buttons();
        let show_tabs = self.show_tab_bar();

        let term_area = div()
            .id("terminal-surface")
            .flex_1()
            .w_full()
            .h_full()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::handle_mouse_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::handle_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .child(TerminalElement {
                view: view_entity,
                focused: self.focus_handle.is_focused(window),
                cursor_visible: self.cursor_visible,
            });

        let mut root = div().flex().flex_col().size_full().overflow_hidden();
        if has_integrated {
            root = root.child(self.render_integrated_titlebar(cx));
        }
        if show_tabs {
            root = root.child(self.render_tab_bar(cx));
        }
        root.child(term_area)
    }
}

struct TerminalElement {
    view: gpui::Entity<TerminalView>,
    focused: bool,
    cursor_visible: bool,
}

impl gpui::Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = CellMetrics;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("derianlokotty-grid".into()))
    }

    fn source_location(&self) -> Option<&'static panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = gpui::Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = gpui::relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (metrics, resize_ops) = self.view.update(cx, |view, _cx| {
            let m = view.measure_metrics(window);
            let mut ops = Vec::new();
            let config = view.config.clone();

            if let Some(tab) = view.tabs.get_mut(view.active_tab) {
                let count = tab.panes.len();
                let kind = tab.active_layout(&config);
                let multi = count > 1 && !tab.zoomed;
                let border = if multi { config.window_border_width } else { 0.0 };
                let gap = if multi { config.window_margin_width } else { 0.0 };
                let area = PaneRect {
                    x: f32::from(bounds.origin.x),
                    y: f32::from(bounds.origin.y),
                    width: f32::from(bounds.size.width),
                    height: f32::from(bounds.size.height),
                };
                let rects = compute_layout(kind, count, tab.active_pane, area, tab.bias, gap);
                let sb_reserve = if config.scrollbar == ScrollbarVisibility::Always {
                    config.scrollbar_width + 4.0
                } else {
                    0.0
                };

                for (pane, rect) in tab.panes.iter_mut().zip(rects) {
                    if rect.is_empty() {
                        pane.last_outer_bounds = Bounds::default();
                        pane.last_grid_bounds = Bounds::default();
                        pane.last_scrollbar = None;
                        continue;
                    }
                    let outer = Bounds::new(
                        point(px(rect.x), px(rect.y)),
                        size(px(rect.width), px(rect.height)),
                    );
                    let inner_rect = rect.inset(border);
                    let inner = Bounds::new(
                        point(px(inner_rect.x), px(inner_rect.y)),
                        size(px(inner_rect.width), px(inner_rect.height)),
                    );
                    let grid_w = (inner_rect.width - config.padding.left - config.padding.right - sb_reserve)
                        .max(m.width);
                    let grid_h = (inner_rect.height - config.padding.top - config.padding.bottom)
                        .max(m.height);
                    pane.last_outer_bounds = outer;
                    pane.last_grid_bounds = Bounds::new(
                        point(
                            px(inner_rect.x + config.padding.left),
                            px(inner_rect.y + config.padding.top),
                        ),
                        size(px(grid_w), px(grid_h)),
                    );
                    pane.last_scrollbar = pane.scrollbar_geometry(inner, &config);

                    let cols = (grid_w / m.width).floor().max(2.0) as u16;
                    let rows = (grid_h / m.height).floor().max(2.0) as u16;
                    ops.push((
                        pane.backend.clone(),
                        cols,
                        rows,
                        m.width.round().max(1.0) as u16,
                        m.height.round().max(1.0) as u16,
                    ));
                }
            }
            (m, ops)
        });

        for (backend, cols, rows, cw, ch) in resize_ops {
            backend.resize(cols, rows, cw, ch);
        }
        metrics
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        metrics: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (config, panes, normal_font, bold_font, italic_font, bold_italic_font) =
            self.view.read(cx).paint_snapshot();

        let scheme = &config.colors;
        let bg_hsla = rgb_to_hsla(scheme.background, config.background_opacity);
        window.paint_quad(fill(bounds, bg_hsla));

        for pane in &panes {
            let border_color = if pane.is_active {
                rgb_to_hsla(config.active_border_color, 1.0)
            } else {
                rgb_to_hsla(config.inactive_border_color, 1.0)
            };
            window.with_content_mask(Some(ContentMask { bounds: pane.outer_bounds }), |window| {
                paint_pane(
                    window,
                    cx,
                    pane,
                    &config,
                    *metrics,
                    self.focused && pane.is_active,
                    self.cursor_visible,
                    &normal_font,
                    &bold_font,
                    &italic_font,
                    &bold_italic_font,
                );
            });
            if pane.draw_border {
                window.paint_quad(PaintQuad {
                    bounds: pane.outer_bounds,
                    corner_radii: Corners::default(),
                    background: gpui::transparent_black().into(),
                    border_widths: Edges::all(px(config.window_border_width)),
                    border_color,
                    border_style: gpui::BorderStyle::Solid,
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_pane(
    window: &mut Window,
    cx: &mut App,
    pane: &PaintPaneSnapshot,
    config: &Config,
    metrics: CellMetrics,
    cursor_focused: bool,
    cursor_visible: bool,
    normal_font: &Font,
    bold_font: &Font,
    italic_font: &Font,
    bold_italic_font: &Font,
) {
    let scheme = &config.colors;
    let bounds = pane.inner_bounds;
    let origin_x = f32::from(bounds.origin.x) + config.padding.left;
    let origin_y = f32::from(bounds.origin.y) + config.padding.top;
    let cell_w = metrics.width;
    let cell_h = metrics.height;
    let font_size = px(config.font_size);

    let term = pane.backend.term.lock();
    let content = term.renderable_content();
    let colors = content.colors;
    let display_offset = content.display_offset;
    let selection = content.selection;
    let cursor = content.cursor;
    let screen_lines = term.grid().screen_lines();
    let num_cols = term.grid().columns();
    let history_len = term.grid().history_size();
    let top_abs_line = history_len.saturating_sub(display_offset);

    let (below_imgs, above_imgs) = {
        let kg = pane.backend.graphics.lock();
        if kg.has_placements() {
            let mut below = Vec::new();
            let mut above = Vec::new();
            for p in kg.placements() {
                let Some(img) = kg.get_image(p.image_id) else {
                    continue;
                };
                let rel_row = p.abs_line as isize - top_abs_line as isize;
                let draw_w = p
                    .cols
                    .map(|c| c as f32 * cell_w)
                    .unwrap_or(img.width as f32);
                let draw_h = p
                    .rows
                    .map(|r| r as f32 * cell_h)
                    .unwrap_or(img.height as f32);
                let img_x = origin_x + p.col as f32 * cell_w + p.x_offset;
                let img_y = origin_y + rel_row as f32 * cell_h + p.y_offset;
                let img_bounds = Bounds::new(point(px(img_x), px(img_y)), size(px(draw_w), px(draw_h)));
                if img_bounds.intersects(&bounds) {
                    let item = (img_bounds, img.image.clone());
                    if p.z_index < 0 {
                        below.push(item);
                    } else {
                        above.push(item);
                    }
                }
            }
            (below, above)
        } else {
            (Vec::new(), Vec::new())
        }
    };

    for (img_bounds, img) in below_imgs {
        let _ = window.paint_image(bounds, img_bounds, Corners::default(), img, 0, false);
    }

    let mut line_text = String::with_capacity(num_cols);
    let mut line_runs: Vec<TextRun> = Vec::with_capacity(16);
    let mut glyph_ops: Vec<(char, f32, f32, Hsla)> = Vec::new();
    let mut text_segments: Vec<(f32, String, Vec<TextRun>, bool)> = Vec::new();

    let mut row_cells: Vec<Vec<(usize, char, Option<Box<[char]>>, Rgb, Rgb, Flags, bool)>> =
        vec![Vec::with_capacity(num_cols); screen_lines];

    for indexed in content.display_iter {
        let line_idx = (indexed.point.line.0 + display_offset as i32) as usize;
        let col_idx = indexed.point.column.0;
        if line_idx >= screen_lines || col_idx >= num_cols {
            continue;
        }
        let cell = indexed.cell;
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER)
            || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }

        let mut fg = resolve_color(cell.fg, colors, scheme);
        let mut bg = resolve_color(cell.bg, colors, scheme);
        let is_default_bg = matches!(
            cell.bg,
            Color::Named(alacritty_terminal::vte::ansi::NamedColor::Background)
        );
        let selected = selection.as_ref().is_some_and(|s| s.contains(indexed.point));

        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if selected {
            bg = scheme.selection_background;
            if let Some(sfg) = scheme.selection_foreground {
                fg = sfg;
            }
        }
        if cell.flags.contains(Flags::DIM) {
            fg = Rgb::new(
                ((fg.r as u16) * 2 / 3) as u8,
                ((fg.g as u16) * 2 / 3) as u8,
                ((fg.b as u16) * 2 / 3) as u8,
            );
        }

        let paint_bg = selected || cell.flags.contains(Flags::INVERSE) || !is_default_bg;
        let zw = cell.zerowidth().map(|slice| slice.to_vec().into_boxed_slice());

        row_cells[line_idx].push((col_idx, cell.c, zw, fg, bg, cell.flags, paint_bg));
    }

    let cursor_point = cursor.point;
    let cursor_shape = match config.cursor_shape {
        CursorShape::Block => match cursor.shape {
            TermCursorShape::Beam => CursorShape::Beam,
            TermCursorShape::Underline => CursorShape::Underline,
            _ => CursorShape::Block,
        },
        other => other,
    };
    drop(term);

    for (row_idx, cells) in row_cells.iter().enumerate() {
        let row_y = origin_y + row_idx as f32 * cell_h;

        let mut bg_run: Option<(usize, usize, Rgb)> = None;
        for &(col_idx, _, _, _, bg, flags, paint_bg) in cells {
            let span = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            if paint_bg {
                match bg_run {
                    Some((start, end, rbg)) if rbg == bg && end == col_idx => {
                        bg_run = Some((start, col_idx + span, rbg));
                    }
                    Some((start, end, rbg)) => {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(origin_x + start as f32 * cell_w), px(row_y)),
                                size(px((end - start) as f32 * cell_w), px(cell_h)),
                            ),
                            rgb_to_hsla(rbg, 1.0),
                        ));
                        bg_run = Some((col_idx, col_idx + span, bg));
                    }
                    None => bg_run = Some((col_idx, col_idx + span, bg)),
                }
            } else if let Some((start, end, rbg)) = bg_run.take() {
                window.paint_quad(fill(
                    Bounds::new(
                        point(px(origin_x + start as f32 * cell_w), px(row_y)),
                        size(px((end - start) as f32 * cell_w), px(cell_h)),
                    ),
                    rgb_to_hsla(rbg, 1.0),
                ));
            }
        }
        if let Some((start, end, rbg)) = bg_run {
            window.paint_quad(fill(
                Bounds::new(
                    point(px(origin_x + start as f32 * cell_w), px(row_y)),
                    size(px((end - start) as f32 * cell_w), px(cell_h)),
                ),
                rgb_to_hsla(rbg, 1.0),
            ));
        }

        text_segments.clear();
        line_text.clear();
        line_runs.clear();
        let mut seg_start_col: Option<usize> = None;
        let mut expected_col: usize = 0;

        let flush_segment = |seg_start: &mut Option<usize>,
                             text: &mut String,
                             runs: &mut Vec<TextRun>,
                             out: &mut Vec<(f32, String, Vec<TextRun>, bool)>| {
            if let Some(start) = seg_start.take()
                && !text.is_empty()
            {
                out.push((
                    origin_x + start as f32 * cell_w,
                    std::mem::take(text),
                    std::mem::take(runs),
                    true,
                ));
            }
        };

        for (col_idx, ch, zw, fg, _bg, flags, _) in cells {
            let col_idx = *col_idx;
            let ch = *ch;
            let flags = *flags;
            let is_wide = flags.contains(Flags::WIDE_CHAR);
            let span = if is_wide { 2 } else { 1 };

            if flags.contains(Flags::HIDDEN) {
                flush_segment(&mut seg_start_col, &mut line_text, &mut line_runs, &mut text_segments);
                continue;
            }

            if config.builtin_glyphs && glyphs::is_builtin_glyph(ch) {
                flush_segment(&mut seg_start_col, &mut line_text, &mut line_runs, &mut text_segments);
                glyph_ops.push((
                    ch,
                    origin_x + col_idx as f32 * cell_w,
                    row_y,
                    rgb_to_hsla(*fg, 1.0),
                ));
                continue;
            }

            let is_non_ascii_wide = is_wide || zw.is_some();
            if is_non_ascii_wide {
                flush_segment(&mut seg_start_col, &mut line_text, &mut line_runs, &mut text_segments);
                let mut cluster = String::with_capacity(8);
                cluster.push(ch);
                if let Some(extra) = zw {
                    for &zc in extra.iter() {
                        cluster.push(zc);
                    }
                }
                let fg_hsla = rgb_to_hsla(*fg, 1.0);
                let font = pick_font(flags, normal_font, bold_font, italic_font, bold_italic_font);
                let run = TextRun {
                    len: cluster.len(),
                    font,
                    color: fg_hsla,
                    background_color: None,
                    underline: make_underline(flags, fg_hsla),
                    strikethrough: make_strike(flags, fg_hsla),
                };
                text_segments.push((origin_x + col_idx as f32 * cell_w, cluster, vec![run], false));
                continue;
            }

            if seg_start_col.is_some() && col_idx != expected_col {
                flush_segment(&mut seg_start_col, &mut line_text, &mut line_runs, &mut text_segments);
            }
            if seg_start_col.is_none() {
                seg_start_col = Some(col_idx);
            }
            expected_col = col_idx + span;

            let before_len = line_text.len();
            line_text.push(ch);
            let added = line_text.len() - before_len;

            let fg_hsla = rgb_to_hsla(*fg, 1.0);
            let font = pick_font(flags, normal_font, bold_font, italic_font, bold_italic_font);
            let underline = make_underline(flags, fg_hsla);
            let strikethrough = make_strike(flags, fg_hsla);

            if let Some(last) = line_runs.last_mut()
                && last.color == fg_hsla
                && last.font == font
                && last.underline == underline
                && last.strikethrough == strikethrough
            {
                last.len += added;
            } else {
                line_runs.push(TextRun {
                    len: added,
                    font,
                    color: fg_hsla,
                    background_color: None,
                    underline,
                    strikethrough,
                });
            }
        }
        flush_segment(&mut seg_start_col, &mut line_text, &mut line_runs, &mut text_segments);

        for (sx, seg_text, seg_runs, force_grid) in &text_segments {
            let fw = if *force_grid { Some(px(cell_w)) } else { None };
            let shaped = window
                .text_system()
                .shape_line(SharedString::from(seg_text.clone()), font_size, seg_runs, fw);
            let _ = shaped.paint(
                point(px(*sx), px(row_y)),
                px(cell_h),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }

    for (ch, gx, gy, fg) in glyph_ops {
        glyphs::paint_builtin_glyph(
            window,
            ch,
            Bounds::new(point(px(gx), px(gy)), size(px(cell_w), px(cell_h))),
            fg,
        );
    }

    let cursor_row = cursor_point.line.0 + display_offset as i32;
    if display_offset == 0 && cursor_row >= 0 && (cursor_row as usize) < screen_lines {
        let cx_pos = origin_x + cursor_point.column.0 as f32 * cell_w;
        let cy_pos = origin_y + cursor_row as f32 * cell_h;
        let cursor_col = rgb_to_hsla(scheme.cursor, 1.0);
        let t = config.cursor_thickness;

        if !cursor_focused {
            window.paint_quad(PaintQuad {
                bounds: Bounds::new(point(px(cx_pos), px(cy_pos)), size(px(cell_w), px(cell_h))),
                corner_radii: Corners::default(),
                background: gpui::transparent_black().into(),
                border_widths: Edges::all(px(1.2)),
                border_color: cursor_col,
                border_style: gpui::BorderStyle::Solid,
            });
        } else if cursor_visible {
            match cursor_shape {
                CursorShape::Block => {
                    window.paint_quad(fill(
                        Bounds::new(point(px(cx_pos), px(cy_pos)), size(px(cell_w), px(cell_h))),
                        cursor_col.opacity(0.75),
                    ));
                }
                CursorShape::Beam => {
                    window.paint_quad(fill(
                        Bounds::new(point(px(cx_pos), px(cy_pos)), size(px(t), px(cell_h))),
                        cursor_col,
                    ));
                }
                CursorShape::Underline => {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(cx_pos), px(cy_pos + cell_h - t)),
                            size(px(cell_w), px(t)),
                        ),
                        cursor_col,
                    ));
                }
            }
        }
    }

    for (img_bounds, img) in above_imgs {
        let _ = window.paint_image(bounds, img_bounds, Corners::default(), img, 0, false);
    }

    if let Some(sb) = pane.scrollbar {
        let track_color = rgb_to_hsla(scheme.background, 0.25);
        window.paint_quad(fill(sb.track, track_color));

        let thumb_rgb = if pane.scrollbar_hovered || pane.scrollbar_dragging {
            scheme.scrollbar_hover
        } else {
            scheme.scrollbar
        };
        let mut thumb_quad = fill(
            sb.thumb,
            rgb_to_hsla(thumb_rgb, if pane.scrollbar_dragging { 0.95 } else { 0.72 }),
        );
        thumb_quad.corner_radii = Corners::all(px(config.scrollbar_width * 0.5));
        window.paint_quad(thumb_quad);
    }
}

#[inline]
fn pick_font(flags: Flags, normal: &Font, bold: &Font, italic: &Font, bold_italic: &Font) -> Font {
    let b = flags.contains(Flags::BOLD);
    let i = flags.contains(Flags::ITALIC);
    match (b, i) {
        (true, true) => bold_italic.clone(),
        (true, false) => bold.clone(),
        (false, true) => italic.clone(),
        (false, false) => normal.clone(),
    }
}

#[inline]
fn make_underline(flags: Flags, color: Hsla) -> Option<UnderlineStyle> {
    if !flags.intersects(Flags::ALL_UNDERLINES) {
        return None;
    }
    let wavy = flags.contains(Flags::UNDERCURL);
    let thickness = if flags.contains(Flags::DOUBLE_UNDERLINE) {
        px(2.0)
    } else {
        px(1.0)
    };
    Some(UnderlineStyle {
        thickness,
        color: Some(color),
        wavy,
    })
}

#[inline]
fn make_strike(flags: Flags, color: Hsla) -> Option<StrikethroughStyle> {
    if !flags.contains(Flags::STRIKEOUT) {
        return None;
    }
    Some(StrikethroughStyle {
        thickness: px(1.0),
        color: Some(color),
    })
}

fn encode_key(event: &KeyDownEvent, mode: TermMode) -> Vec<u8> {
    let ks = &event.keystroke;
    let mods = &ks.modifiers;
    let app_cursor = mode.contains(TermMode::APP_CURSOR);

    let seq: Option<&[u8]> = match ks.key.as_str() {
        "enter" => Some(b"\r"),
        "backspace" => Some(if mods.control { b"\x17" } else { b"\x7f" }),
        "tab" => Some(if mods.shift { b"\x1b[Z" } else { b"\t" }),
        "escape" => Some(b"\x1b"),
        "up" => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }),
        "down" => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }),
        "right" => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }),
        "left" => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }),
        "home" => Some(if app_cursor { b"\x1bOH" } else { b"\x1b[H" }),
        "end" => Some(if app_cursor { b"\x1bOF" } else { b"\x1b[F" }),
        "insert" => Some(b"\x1b[2~"),
        "delete" => Some(b"\x1b[3~"),
        "pageup" => Some(b"\x1b[5~"),
        "pagedown" => Some(b"\x1b[6~"),
        "f1" => Some(b"\x1bOP"),
        "f2" => Some(b"\x1bOQ"),
        "f3" => Some(b"\x1bOR"),
        "f4" => Some(b"\x1bOS"),
        "f5" => Some(b"\x1b[15~"),
        "f6" => Some(b"\x1b[17~"),
        "f7" => Some(b"\x1b[18~"),
        "f8" => Some(b"\x1b[19~"),
        "f9" => Some(b"\x1b[20~"),
        "f10" => Some(b"\x1b[21~"),
        "f11" => Some(b"\x1b[23~"),
        "f12" => Some(b"\x1b[24~"),
        _ => None,
    };

    if let Some(s) = seq {
        let mut out = Vec::with_capacity(s.len() + 1);
        if mods.alt && ks.key != "escape" {
            out.push(0x1b);
        }
        out.extend_from_slice(s);
        return out;
    }

    if mods.control && !mods.alt {
        if ks.key.len() == 1 {
            let b = ks.key.as_bytes()[0].to_ascii_lowercase();
            let ctrl = match b {
                b'a'..=b'z' => Some(b - b'a' + 1),
                b'@' | b' ' => Some(0x00),
                b'[' => Some(0x1b),
                b'\\' => Some(0x1c),
                b']' => Some(0x1d),
                b'^' | b'6' => Some(0x1e),
                b'_' | b'-' => Some(0x1f),
                _ => None,
            };
            if let Some(code) = ctrl {
                return vec![code];
            }
        }
        if ks.key == "space" {
            return vec![0x00];
        }
    }

    if let Some(key_char) = &ks.key_char {
        let mut out = Vec::with_capacity(key_char.len() + 1);
        if mods.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(key_char.as_bytes());
        return out;
    }

    if ks.key == "space" {
        return if mods.alt { vec![0x1b, b' '] } else { vec![b' '] };
    }

    if ks.key.chars().count() == 1 && !mods.control && !mods.platform {
        let mut out = Vec::with_capacity(ks.key.len() + 1);
        if mods.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(ks.key.as_bytes());
        return out;
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_fallback_picks_installed_mono() {
        let installed = vec![
            "Arial".to_string(),
            "Consolas".to_string(),
            "Segoe UI".to_string(),
        ];
        assert_eq!(
            resolve_installed_font("Nonexistent Font", &installed),
            "Consolas"
        );
        assert_eq!(resolve_installed_font("monospace", &installed), "Consolas");
        assert_eq!(resolve_installed_font("consolas", &installed), "Consolas");
    }
}
