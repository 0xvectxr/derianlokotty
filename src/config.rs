use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::layout::LayoutKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
        }
    }

    pub fn to_rgba_u32(self, alpha: f32) -> u32 {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | a
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let hex = s.strip_prefix('#').or_else(|| s.strip_prefix("0x"))?;
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
                Some(Self::new(r * 17, g * 17, b * 17))
            }
            6 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                Some(Self::from_hex(val))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorScheme {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub cursor_text: Option<Rgb>,
    pub selection_foreground: Option<Rgb>,
    pub selection_background: Rgb,
    pub url_color: Rgb,
    pub scrollbar: Rgb,
    pub scrollbar_hover: Rgb,
    pub ansi: [Rgb; 16],
    pub extended: HashMap<u8, Rgb>,
}

impl Default for ColorScheme {
    /// Neutral kitty-compatible default palette.
    fn default() -> Self {
        Self {
            foreground: Rgb::from_hex(0xdddddd),
            background: Rgb::from_hex(0x000000),
            cursor: Rgb::from_hex(0xcccccc),
            cursor_text: Some(Rgb::from_hex(0x111111)),
            selection_foreground: Some(Rgb::from_hex(0x000000)),
            selection_background: Rgb::from_hex(0xfffacd),
            url_color: Rgb::from_hex(0x0087bd),
            scrollbar: Rgb::from_hex(0x666666),
            scrollbar_hover: Rgb::from_hex(0xaaaaaa),
            ansi: [
                Rgb::from_hex(0x000000), // 0 black
                Rgb::from_hex(0xcc0403), // 1 red
                Rgb::from_hex(0x19cb00), // 2 green
                Rgb::from_hex(0xcecb00), // 3 yellow
                Rgb::from_hex(0x0d73cc), // 4 blue
                Rgb::from_hex(0xcb1ed1), // 5 magenta
                Rgb::from_hex(0x0dcdcd), // 6 cyan
                Rgb::from_hex(0xdddddd), // 7 white
                Rgb::from_hex(0x767676), // 8 bright black
                Rgb::from_hex(0xf2201f), // 9 bright red
                Rgb::from_hex(0x23fd00), // 10 bright green
                Rgb::from_hex(0xfffd00), // 11 bright yellow
                Rgb::from_hex(0x1a8fff), // 12 bright blue
                Rgb::from_hex(0xfd28ff), // 13 bright magenta
                Rgb::from_hex(0x14ffff), // 14 bright cyan
                Rgb::from_hex(0xffffff), // 15 bright white
            ],
            extended: HashMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurMode {
    None,
    Acrylic,
    Kawase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarVisibility {
    Always,
    Auto,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabBarVisibility {
    Auto,
    Always,
    Hidden,
}

/// WezTerm-compatible window decorations bitflags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowDecorations(pub u8);

impl WindowDecorations {
    pub const NONE: Self = Self(0);
    pub const TITLE: Self = Self(1 << 0);
    pub const RESIZE: Self = Self(1 << 1);
    pub const INTEGRATED_BUTTONS: Self = Self(1 << 2);

    pub const DEFAULT: Self = Self(Self::TITLE.0 | Self::RESIZE.0);

    pub fn has_title(self) -> bool {
        (self.0 & Self::TITLE.0) != 0
    }

    pub fn has_resize(self) -> bool {
        (self.0 & Self::RESIZE.0) != 0
    }

    pub fn has_integrated_buttons(self) -> bool {
        (self.0 & Self::INTEGRATED_BUTTONS.0) != 0
    }

    pub fn is_none(self) -> bool {
        self.0 == 0
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut bits = 0u8;
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("none") || trimmed.is_empty() {
            return Some(Self::NONE);
        }
        for part in trimmed.split('|') {
            let token = part.trim().to_ascii_uppercase().replace('-', "_");
            match token.as_str() {
                "NONE" => return Some(Self::NONE),
                "TITLE" => bits |= Self::TITLE.0,
                "RESIZE" => bits |= Self::RESIZE.0,
                "INTEGRATED_BUTTONS" => bits |= Self::INTEGRATED_BUTTONS.0,
                "FULL" | "DEFAULT" => bits |= Self::TITLE.0 | Self::RESIZE.0,
                _ => return None,
            }
        }
        Some(Self(bits))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Padding {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Default for Padding {
    fn default() -> Self {
        Self {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        }
    }
}

impl Padding {
    pub fn parse(s: &str) -> Option<Self> {
        let vals: Vec<f32> = s
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .map(|t| t.trim_end_matches("px").parse::<f32>())
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        match vals.as_slice() {
            [a] => Some(Self {
                top: a.max(0.0),
                right: a.max(0.0),
                bottom: a.max(0.0),
                left: a.max(0.0),
            }),
            [v, h] => Some(Self {
                top: v.max(0.0),
                right: h.max(0.0),
                bottom: v.max(0.0),
                left: h.max(0.0),
            }),
            [t, r, b, l] => Some(Self {
                top: t.max(0.0),
                right: r.max(0.0),
                bottom: b.max(0.0),
                left: l.max(0.0),
            }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellMetric {
    /// Multiplier relative to font metrics (e.g. 1.0, 1.2)
    Scale(f32),
    /// Absolute pixels (e.g. 20px)
    Pixels(f32),
}

impl CellMetric {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(px) = s.strip_suffix("px") {
            let v = px.trim().parse::<f32>().ok()?;
            return (v > 0.0).then_some(Self::Pixels(v));
        }
        if let Some(pct) = s.strip_suffix('%') {
            let v = pct.trim().parse::<f32>().ok()?;
            return (v > 0.0).then_some(Self::Scale(v / 100.0));
        }
        let v = s.parse::<f32>().ok()?;
        (v > 0.0).then_some(Self::Scale(v))
    }

    pub fn resolve(self, base: f32) -> f32 {
        match self {
            Self::Scale(s) => (base * s).max(1.0),
            Self::Pixels(p) => p.max(1.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    // Appearance & colors
    pub colors: ColorScheme,
    pub background_opacity: f32,
    pub blur_mode: BlurMode,
    pub padding: Padding,

    // Font
    pub font_family: String,
    pub bold_font_family: Option<String>,
    pub italic_font_family: Option<String>,
    pub bold_italic_font_family: Option<String>,
    pub emoji_font_family: Option<String>,
    pub font_size: f32,
    pub font_weight: u16,
    pub bold_font_weight: u16,
    pub line_height: CellMetric,
    pub cell_width: CellMetric,

    // Rendering features
    pub builtin_glyphs: bool,
    pub color_emoji: bool,
    pub kitty_graphics: bool,
    pub kitty_graphics_max_bytes: usize,

    // Cursor
    pub cursor_shape: CursorShape,
    pub cursor_blink_interval: f32,
    pub cursor_thickness: f32,

    // Shell
    pub shell: Option<String>,
    pub shell_args: Vec<String>,

    // Window
    pub title: String,
    pub window_decorations: WindowDecorations,
    pub initial_cols: u16,
    pub initial_rows: u16,

    // Scrollbar & history
    pub scrollbar: ScrollbarVisibility,
    pub scrollbar_width: f32,
    pub scrollback_lines: usize,

    // Multiplexing (kitty-style layouts, borders, tabs)
    pub enabled_layouts: Vec<LayoutKind>,
    pub window_border_width: f32,
    pub window_margin_width: f32,
    pub active_border_color: Rgb,
    pub inactive_border_color: Rgb,
    pub tab_bar: TabBarVisibility,

    // Internal tracking for hot reload
    pub watched_files: Vec<(PathBuf, Option<SystemTime>)>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            colors: ColorScheme::default(),
            background_opacity: 1.0,
            blur_mode: BlurMode::None,
            padding: Padding::default(),
            font_family: "monospace".to_string(),
            bold_font_family: None,
            italic_font_family: None,
            bold_italic_font_family: None,
            emoji_font_family: None,
            font_size: 11.0,
            font_weight: 400,
            bold_font_weight: 700,
            line_height: CellMetric::Scale(1.0),
            cell_width: CellMetric::Scale(1.0),
            builtin_glyphs: true,
            color_emoji: true,
            kitty_graphics: true,
            kitty_graphics_max_bytes: 64 * 1024 * 1024,
            cursor_shape: CursorShape::Block,
            cursor_blink_interval: 0.5,
            cursor_thickness: 1.5,
            shell: None,
            shell_args: Vec::new(),
            title: "derianlokotty".to_string(),
            window_decorations: WindowDecorations::DEFAULT,
            initial_cols: 80,
            initial_rows: 24,
            scrollbar: ScrollbarVisibility::Auto,
            scrollbar_width: 8.0,
            scrollback_lines: 10_000,
            enabled_layouts: LayoutKind::default_list(),
            window_border_width: 1.0,
            window_margin_width: 0.0,
            active_border_color: Rgb::from_hex(0xaaaaaa),
            inactive_border_color: Rgb::from_hex(0x3a3a3a),
            tab_bar: TabBarVisibility::Auto,
            watched_files: Vec::new(),
        }
    }
}

impl Config {
    /// Returns the primary home directory on Windows (`%USERPROFILE%`) and Unix (`$HOME`).
    pub fn home_dir() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            env::var_os("USERPROFILE")
                .or_else(|| env::var_os("HOME"))
                .map(PathBuf::from)
        }
        #[cfg(not(target_os = "windows"))]
        {
            env::var_os("HOME").map(PathBuf::from)
        }
    }

    /// Resolves `~/.config/derianlokotty/derian.conf` (or `%USERPROFILE%\.config\derianlokotty\derian.conf`).
    pub fn config_path() -> PathBuf {
        #[cfg(not(target_os = "windows"))]
        {
            if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
                let candidate = PathBuf::from(xdg)
                    .join("derianlokotty")
                    .join("derian.conf");
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        if let Some(home) = Self::home_dir() {
            return home
                .join(".config")
                .join("derianlokotty")
                .join("derian.conf");
        }
        PathBuf::from("derian.conf")
    }

    /// Writes a helpful starter config file if it doesn't exist yet.
    pub fn write_default_if_missing(path: &Path) {
        if path.exists() {
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, DEFAULT_CONFIG_TEMPLATE);
    }

    /// Loads config from the standard path, creating a commented default if absent.
    pub fn load() -> Self {
        let path = Self::config_path();
        Self::write_default_if_missing(&path);
        Self::load_from(&path)
    }

    /// Loads config from a specific file path, resolving recursive `include` directives.
    pub fn load_from(path: &Path) -> Self {
        let mut cfg = Self::default();
        let mut visited = HashSet::new();
        cfg.load_file_recursive(path, &mut visited);
        cfg
    }

    /// Checks whether any loaded config or included file has been modified on disk.
    pub fn has_changed(&self) -> bool {
        for (path, prev_mtime) in &self.watched_files {
            let cur_mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
            if cur_mtime != *prev_mtime {
                return true;
            }
        }
        false
    }

    fn load_file_recursive(&mut self, path: &Path, visited: &mut HashSet<PathBuf>) {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !visited.insert(canonical.clone()) {
            return;
        }
        let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
        self.watched_files.push((path.to_path_buf(), mtime));

        let Ok(contents) = fs::read_to_string(path) else {
            return;
        };
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, rest)) = split_key_value(line) else {
                continue;
            };
            let value = strip_inline_comment(rest).trim();
            if value.is_empty() && key != "shell_args" {
                continue;
            }
            if key == "include" {
                let inc_path = resolve_include_path(base_dir, unquote(value));
                self.load_file_recursive(&inc_path, visited);
                continue;
            }
            self.apply_kv(key, value);
        }
    }

    fn apply_kv(&mut self, key: &str, value: &str) {
        let val = unquote(value);
        match key {
            // Colorscheme
            "foreground" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.foreground = c;
                }
            }
            "background" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.background = c;
                }
            }
            "cursor" | "cursor_color" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.cursor = c;
                }
            }
            "cursor_text_color" => {
                if val.eq_ignore_ascii_case("background") || val.eq_ignore_ascii_case("none") {
                    self.colors.cursor_text = None;
                } else if let Some(c) = Rgb::parse(val) {
                    self.colors.cursor_text = Some(c);
                }
            }
            "selection_foreground" => {
                if val.eq_ignore_ascii_case("none") {
                    self.colors.selection_foreground = None;
                } else if let Some(c) = Rgb::parse(val) {
                    self.colors.selection_foreground = Some(c);
                }
            }
            "selection_background" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.selection_background = c;
                }
            }
            "url_color" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.url_color = c;
                }
            }
            "scrollbar_color" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.scrollbar = c;
                }
            }
            "scrollbar_hover_color" => {
                if let Some(c) = Rgb::parse(val) {
                    self.colors.scrollbar_hover = c;
                }
            }
            "color_emoji" | "full_color_emoji" => {
                if let Some(b) = parse_bool(val) {
                    self.color_emoji = b;
                }
            }
            k if k.starts_with("color") => {
                if let Ok(idx) = k[5..].parse::<u8>()
                    && let Some(c) = Rgb::parse(val)
                {
                    if (idx as usize) < 16 {
                        self.colors.ansi[idx as usize] = c;
                    } else {
                        self.colors.extended.insert(idx, c);
                    }
                }
            }

            // Font
            "font_family" => {
                if !val.is_empty() {
                    self.font_family = val.to_string();
                }
            }
            "bold_font_family" | "bold_font" => {
                self.bold_font_family = parse_opt_string(val);
            }
            "italic_font_family" | "italic_font" => {
                self.italic_font_family = parse_opt_string(val);
            }
            "bold_italic_font_family" | "bold_italic_font" => {
                self.bold_italic_font_family = parse_opt_string(val);
            }
            "emoji_font_family" => {
                self.emoji_font_family = parse_opt_string(val);
            }
            "font_size" => {
                if let Ok(sz) = val.parse::<f32>()
                    && sz >= 4.0
                {
                    self.font_size = sz.min(128.0);
                }
            }
            "font_weight" => {
                if let Some(w) = parse_font_weight(val) {
                    self.font_weight = w;
                }
            }
            "bold_font_weight" => {
                if let Some(w) = parse_font_weight(val) {
                    self.bold_font_weight = w;
                }
            }
            "line_height" | "cell_height" => {
                if let Some(m) = CellMetric::parse(val) {
                    self.line_height = m;
                }
            }
            "cell_width" => {
                if let Some(m) = CellMetric::parse(val) {
                    self.cell_width = m;
                }
            }

            // Builtin glyphs & emojis & kitty graphics
            "builtin_glyphs" => {
                if let Some(b) = parse_bool(val) {
                    self.builtin_glyphs = b;
                }
            }
            "kitty_graphics" | "enable_kitty_graphics" => {
                if let Some(b) = parse_bool(val) {
                    self.kitty_graphics = b;
                }
            }
            "kitty_graphics_max_mb" => {
                if let Ok(mb) = val.parse::<usize>() {
                    self.kitty_graphics_max_bytes = mb.clamp(4, 1024) * 1024 * 1024;
                }
            }

            // Cursor
            "cursor_shape" => {
                self.cursor_shape = match val.to_ascii_lowercase().as_str() {
                    "block" => CursorShape::Block,
                    "beam" | "bar" => CursorShape::Beam,
                    "underline" => CursorShape::Underline,
                    _ => self.cursor_shape,
                };
            }
            "cursor_blink_interval" => {
                if let Ok(sec) = val.parse::<f32>() {
                    self.cursor_blink_interval = sec.max(0.0);
                }
            }
            "cursor_thickness" | "cursor_beam_thickness" | "cursor_underline_thickness" => {
                if let Ok(t) = val.trim_end_matches("px").parse::<f32>() {
                    self.cursor_thickness = t.clamp(0.5, 16.0);
                }
            }

            // Opacity & Blur
            "background_opacity" | "opacity" => {
                if let Ok(op) = val.parse::<f32>() {
                    self.background_opacity = op.clamp(0.0, 1.0);
                }
            }
            "blur_mode" | "background_blur" | "blur" => {
                self.blur_mode = match val.to_ascii_lowercase().as_str() {
                    "none" | "no" | "false" | "off" | "0" => BlurMode::None,
                    "acrylic" => BlurMode::Acrylic,
                    "kawase" | "dual_kawase" | "dual-kawase" | "blur" | "true" | "yes" => {
                        BlurMode::Kawase
                    }
                    other => {
                        if let Ok(n) = other.parse::<f32>() {
                            if n > 0.0 {
                                BlurMode::Kawase
                            } else {
                                BlurMode::None
                            }
                        } else {
                            self.blur_mode
                        }
                    }
                };
            }

            // Padding
            "padding" | "window_padding_width" => {
                if let Some(p) = Padding::parse(val) {
                    self.padding = p;
                }
            }

            // Shell
            "shell" => {
                self.shell = match val.to_ascii_lowercase().as_str() {
                    "" | "." | "auto" | "default" => None,
                    _ => {
                        let expanded = expand_env(val);
                        let parts = split_shell_words(&expanded);
                        if let Some((first, rest)) = parts.split_first() {
                            if !rest.is_empty() && self.shell_args.is_empty() {
                                self.shell_args = rest.to_vec();
                            }
                            Some(first.clone())
                        } else {
                            None
                        }
                    }
                };
            }
            "shell_args" => {
                self.shell_args = split_shell_words(&expand_env(val));
            }

            // Window
            "title" => {
                self.title = val.to_string();
            }
            "window_decorations" => {
                if let Some(d) = WindowDecorations::parse(val) {
                    self.window_decorations = d;
                }
            }
            "initial_cols" => {
                if let Ok(c) = val.parse::<u16>() {
                    self.initial_cols = c.clamp(10, 500);
                }
            }
            "initial_rows" => {
                if let Ok(r) = val.parse::<u16>() {
                    self.initial_rows = r.clamp(4, 300);
                }
            }

            // Scrollbar & history
            "scrollbar" | "scrollbar_visibility" => {
                self.scrollbar = match val.to_ascii_lowercase().as_str() {
                    "always" | "on" | "yes" | "true" | "show" | "visible" => {
                        ScrollbarVisibility::Always
                    }
                    "never" | "off" | "no" | "false" | "hide" | "hidden" => {
                        ScrollbarVisibility::Never
                    }
                    "auto" | "hover" => ScrollbarVisibility::Auto,
                    _ => self.scrollbar,
                };
            }
            "scrollbar_width" => {
                if let Ok(w) = val.trim_end_matches("px").parse::<f32>() {
                    self.scrollbar_width = w.clamp(3.0, 24.0);
                }
            }
            "scrollback_lines" => {
                if let Ok(n) = val.parse::<usize>() {
                    self.scrollback_lines = n.min(1_000_000);
                }
            }

            // Multiplexing (layouts, borders, tab bar)
            "enabled_layouts" => {
                self.enabled_layouts = LayoutKind::parse_list(val);
            }
            "window_border_width" => {
                if let Ok(w) = val.trim_end_matches("px").trim_end_matches("pt").parse::<f32>() {
                    self.window_border_width = w.clamp(0.0, 12.0);
                }
            }
            "window_margin_width" => {
                if let Ok(w) = val.trim_end_matches("px").trim_end_matches("pt").parse::<f32>() {
                    self.window_margin_width = w.clamp(0.0, 48.0);
                }
            }
            "active_border_color" => {
                if let Some(c) = Rgb::parse(val) {
                    self.active_border_color = c;
                }
            }
            "inactive_border_color" => {
                if let Some(c) = Rgb::parse(val) {
                    self.inactive_border_color = c;
                }
            }
            "tab_bar" | "tab_bar_style" => {
                self.tab_bar = match val.to_ascii_lowercase().as_str() {
                    "always" | "on" | "yes" | "true" | "show" => TabBarVisibility::Always,
                    "hidden" | "never" | "off" | "no" | "false" => TabBarVisibility::Hidden,
                    _ => TabBarVisibility::Auto,
                };
            }

            _ => {}
        }
    }
}

fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(|c: char| c.is_ascii_whitespace())?;
    let key = line[..idx].trim();
    let rest = line[idx..].trim_start();
    if key.is_empty() {
        None
    } else {
        Some((key, rest))
    }
}

fn strip_inline_comment(s: &str) -> &str {
    // Do not strip `#` in hex colors like `#cdd6f4` or inside quotes.
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'#' if !in_single && !in_double => {
                if i > 0 && bytes[i - 1].is_ascii_whitespace() {
                    return &s[..i];
                }
            }
            _ => {}
        }
    }
    s
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn parse_opt_string(s: &str) -> Option<String> {
    if s.is_empty() || s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(s.to_string())
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" | "on" => Some(true),
        "no" | "false" | "0" | "off" => Some(false),
        _ => None,
    }
}

fn parse_font_weight(s: &str) -> Option<u16> {
    if let Ok(n) = s.parse::<u16>() {
        return Some(n.clamp(100, 900));
    }
    match s.to_ascii_lowercase().as_str() {
        "thin" => Some(100),
        "extralight" | "extra_light" | "ultralight" => Some(200),
        "light" => Some(300),
        "normal" | "regular" => Some(400),
        "medium" => Some(500),
        "semibold" | "semi_bold" | "demibold" => Some(600),
        "bold" => Some(700),
        "extrabold" | "extra_bold" | "ultrabold" => Some(800),
        "black" | "heavy" => Some(900),
        _ => None,
    }
}

fn expand_env(input: &str) -> String {
    let mut out = input.to_string();

    // Expand leading ~
    if let Some(rest) = out.strip_prefix("~/").or_else(|| out.strip_prefix("~\\")) {
        if let Some(home) = Config::home_dir() {
            out = home.join(rest).to_string_lossy().into_owned();
        }
    } else if out == "~"
        && let Some(home) = Config::home_dir()
    {
        out = home.to_string_lossy().into_owned();
    }

    // Expand %VAR%
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if !name.is_empty()
                && let Ok(val) = env::var(name)
            {
                result.push_str(&val);
            } else {
                result.push('%');
                result.push_str(name);
                result.push('%');
            }
            rest = &after[end + 1..];
        } else {
            result.push('%');
            rest = after;
        }
    }
    result.push_str(rest);

    // Expand $VAR and ${VAR}
    let mut final_out = String::with_capacity(result.len());
    let bytes = result.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'{' {
                if let Some(end) = result[i + 2..].find('}') {
                    let name = &result[i + 2..i + 2 + end];
                    if let Ok(val) = env::var(name) {
                        final_out.push_str(&val);
                    }
                    i = i + 2 + end + 1;
                    continue;
                }
            } else if bytes[i + 1].is_ascii_alphanumeric() || bytes[i + 1] == b'_' {
                let mut end = i + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                let name = &result[i + 1..end];
                if let Ok(val) = env::var(name) {
                    final_out.push_str(&val);
                }
                i = end;
                continue;
            }
        }
        final_out.push(bytes[i] as char);
        i += 1;
    }

    final_out
}

fn resolve_include_path(base_dir: &Path, raw: &str) -> PathBuf {
    let expanded = expand_env(raw);
    let p = PathBuf::from(&expanded);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn split_shell_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    for ch in s.chars() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            c if c.is_ascii_whitespace() && !in_single && !in_double => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

const DEFAULT_CONFIG_TEMPLATE: &str = r#"# vim:fileencoding=utf-8:foldmethod=marker
# derianlokotty configuration.
# All defaults are commented out below; uncomment to customize.
# Changes are hot-reloaded automatically, or press Ctrl+Shift+R (Cmd+R on macOS).
# Use `lokote themes` and `lokote fonts` to apply themes and fonts.

#: Fonts {{{

#: You can specify different fonts for bold/italic/bold-italic variants.
#: If `font_family` is `monospace` or not installed, derianlokotty selects
#: an available system monospace fallback automatically.

# font_family      monospace
# bold_font        auto
# italic_font      auto
# bold_italic_font auto
# emoji_font_family auto

# font_size 11.0
# font_weight 400
# bold_font_weight 700

#: Line height and cell width accept multipliers (1.0), percentages (110%), or pixels (18px).
# line_height 1.0
# cell_width  1.0

#: Pixel-snapped vector rendering for box drawing, block elements, braille, and powerline.
# builtin_glyphs yes

#: Full-color emoji fallback font rendering.
# color_emoji yes

#: }}}

#: Cursor customization {{{

#: cursor_shape: block | beam | underline
# cursor_shape          block
# cursor_blink_interval 0.5
# cursor_thickness      1.5

#: }}}

#: Scrollback {{{

# scrollback_lines 10000

#: scrollbar: always | auto | never
# scrollbar       auto
# scrollbar_width 8

#: }}}

#: Window layout {{{

# initial_cols 80
# initial_rows 24

#: padding: <all> | <vertical horizontal> | <top right bottom left>
# padding 0

#: window decorations: NONE | TITLE | RESIZE | INTEGRATED_BUTTONS (combine with |)
# window_decorations TITLE | RESIZE

#: Multiplexing layouts (first is default). Built-in: tall, fat, grid, horizontal, vertical, stack
# enabled_layouts       tall,fat,grid,horizontal,vertical,stack
# window_border_width   1.0
# window_margin_width   0.0
# active_border_color   #aaaaaa
# inactive_border_color #3a3a3a
#: tab_bar: auto (show with 2+ tabs) | always | hidden
# tab_bar               auto

# title derianlokotty

#: }}}

#: Color scheme {{{

#: You can import another config or colorscheme file:
# include ./themes/my-theme.conf

# foreground            #dddddd
# background            #000000
# background_opacity    1.0

#: blur_mode: none/acrylic/kawase
# blur_mode             none

# cursor                #cccccc
# cursor_text_color     #111111
# selection_foreground  #000000
# selection_background  #fffacd
# url_color             #0087bd
# scrollbar_color       #666666
# scrollbar_hover_color #aaaaaa

#: Black
# color0  #000000
# color8  #767676

#: Red
# color1  #cc0403
# color9  #f2201f

#: Green
# color2  #19cb00
# color10 #23fd00

#: Yellow
# color3  #cecb00
# color11 #fffd00

#: Blue
# color4  #0d73cc
# color12 #1a8fff

#: Magenta
# color5  #cb1ed1
# color13 #fd28ff

#: Cyan
# color6  #0dcdcd
# color14 #14ffff

#: White
# color7  #dddddd
# color15 #ffffff

#: }}}

#: Advanced {{{

#: Shell to run. Leave as `auto` to use the OS default shell.
# shell auto
# shell_args

#: Enable or disable Kitty Graphics Protocol (icat).
# kitty_graphics yes
# kitty_graphics_max_mb 64

#: }}}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kitty_style_and_include() {
        let dir = std::env::temp_dir().join("derianlokotty_cfg_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let theme = dir.join("theme.conf");
        fs::write(
            &theme,
            "foreground #ffffff\nbackground #000000\ncolor1 #ff0000\ncolor200 #123456\n",
        )
        .unwrap();

        let main = dir.join("derian.conf");
        fs::write(
            &main,
            r#"
include theme.conf
font_family "JetBrains Mono"
font_size 14.5
font_weight medium
line_height 1.25
cell_width 1.05
builtin_glyphs yes
color_emoji no
cursor_shape beam
background_opacity 0.85
blur_mode acrylic
padding 4 8 12 16
window_decorations INTEGRATED_BUTTONS | RESIZE
scrollbar always
shell pwsh
shell_args -NoLogo -NoProfile
"#,
        )
        .unwrap();

        let cfg = Config::load_from(&main);
        assert_eq!(cfg.colors.foreground, Rgb::from_hex(0xffffff));
        assert_eq!(cfg.colors.background, Rgb::from_hex(0x000000));
        assert_eq!(cfg.colors.ansi[1], Rgb::from_hex(0xff0000));
        assert_eq!(cfg.colors.extended.get(&200), Some(&Rgb::from_hex(0x123456)));
        assert_eq!(cfg.font_family, "JetBrains Mono");
        assert_eq!(cfg.font_size, 14.5);
        assert_eq!(cfg.font_weight, 500);
        assert_eq!(cfg.line_height, CellMetric::Scale(1.25));
        assert_eq!(cfg.cell_width, CellMetric::Scale(1.05));
        assert!(cfg.builtin_glyphs);
        assert!(!cfg.color_emoji);
        assert_eq!(cfg.cursor_shape, CursorShape::Beam);
        assert_eq!(cfg.background_opacity, 0.85);
        assert_eq!(cfg.blur_mode, BlurMode::Acrylic);
        assert_eq!(
            cfg.padding,
            Padding {
                top: 4.0,
                right: 8.0,
                bottom: 12.0,
                left: 16.0
            }
        );
        assert!(cfg.window_decorations.has_integrated_buttons());
        assert!(cfg.window_decorations.has_resize());
        assert!(!cfg.window_decorations.has_title());
        assert_eq!(cfg.scrollbar, ScrollbarVisibility::Always);
        assert_eq!(cfg.shell.as_deref(), Some("pwsh"));
        assert_eq!(cfg.shell_args, vec!["-NoLogo", "-NoProfile"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn include_cycle_terminates() {
        let dir = std::env::temp_dir().join("derianlokotty_cycle_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let a = dir.join("a.conf");
        let b = dir.join("b.conf");
        fs::write(&a, "include b.conf\nfont_size 15\n").unwrap();
        fs::write(&b, "include a.conf\nfont_weight bold\n").unwrap();

        let cfg = Config::load_from(&a);
        assert_eq!(cfg.font_size, 15.0);
        assert_eq!(cfg.font_weight, 700);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decorations_parse_variants() {
        assert_eq!(
            WindowDecorations::parse("NONE"),
            Some(WindowDecorations::NONE)
        );
        assert_eq!(
            WindowDecorations::parse("TITLE | RESIZE"),
            Some(WindowDecorations::DEFAULT)
        );
        let d = WindowDecorations::parse("TITLE").unwrap();
        assert!(d.has_title() && !d.has_resize() && !d.has_integrated_buttons());
    }
}
