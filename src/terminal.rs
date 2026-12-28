use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{Config as TermConfig, Term, TermMode};
#[cfg(unix)]
const PTY_READ_WRITE_TOKEN: usize = 0;
#[cfg(unix)]
const PTY_CHILD_EVENT_TOKEN: usize = 1;
use alacritty_terminal::tty::{
    self, ChildEvent, EventedPty, EventedReadWrite, Options as PtyOptions, Shell,
};
#[cfg(windows)]
use alacritty_terminal::tty::{PTY_CHILD_EVENT_TOKEN, PTY_READ_WRITE_TOKEN};
use alacritty_terminal::vte::ansi::{Color, Handler as _, NamedColor, Processor, Rgb as TermRgb};
use parking_lot::Mutex;
use polling::{Event as PollEvent, Events, PollMode, Poller};

use crate::config::{ColorScheme, Config, Rgb};
use crate::kitty_graphics::{ApcEvent, ApcFilter, CursorPos, KittyGraphics};

const READ_BUFFER_SIZE: usize = 64 * 1024;
const MAX_LOCKED_READ: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct TermDimensions {
    pub columns: usize,
    pub screen_lines: usize,
}

impl Dimensions for TermDimensions {
    fn total_lines(&self) -> usize {
        self.screen_lines
    }

    fn screen_lines(&self) -> usize {
        self.screen_lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

enum PtyMsg {
    Input(Vec<u8>),
    Resize(WindowSize),
    Shutdown,
}

struct WriteChunk {
    bytes: Vec<u8>,
    written: usize,
}

/// Shared terminal event state written by alacritty's event listener.
#[derive(Default)]
pub struct EventState {
    pub title: Option<String>,
    pub title_dirty: bool,
    pub bell: bool,
}

#[derive(Clone)]
pub struct EventProxy {
    state: Arc<Mutex<EventState>>,
    msg_tx: async_channel::Sender<PtyMsg>,
    poller: Arc<Poller>,
    wakeup_tx: async_channel::Sender<()>,
    size: Arc<Mutex<(u16, u16, u16, u16)>>,
}

impl EventProxy {
    fn send_input(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.msg_tx.try_send(PtyMsg::Input(bytes));
            let _ = self.poller.notify();
        }
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::Title(title) => {
                let mut st = self.state.lock();
                st.title = Some(title);
                st.title_dirty = true;
                let _ = self.wakeup_tx.try_send(());
            }
            Event::ResetTitle => {
                let mut st = self.state.lock();
                st.title = None;
                st.title_dirty = true;
                let _ = self.wakeup_tx.try_send(());
            }
            Event::PtyWrite(text) => {
                self.send_input(text.into_bytes());
            }
            Event::TextAreaSizeRequest(callback) => {
                let (cols, rows, cell_w, cell_h) = *self.size.lock();
                let resp = callback(WindowSize {
                    num_lines: rows,
                    num_cols: cols,
                    cell_width: cell_w,
                    cell_height: cell_h,
                });
                self.send_input(resp.into_bytes());
            }
            Event::Wakeup => {
                let _ = self.wakeup_tx.try_send(());
            }
            Event::Bell => {
                let mut st = self.state.lock();
                st.bell = true;
                let _ = self.wakeup_tx.try_send(());
            }
            Event::Exit => {
                let _ = self.wakeup_tx.try_send(());
            }
            _ => {}
        }
    }
}

pub struct TerminalBackend {
    pub term: Arc<Mutex<Term<EventProxy>>>,
    pub graphics: Arc<Mutex<KittyGraphics>>,
    pub event_state: Arc<Mutex<EventState>>,
    pub child_exited: Arc<AtomicBool>,
    pub wakeup_rx: async_channel::Receiver<()>,
    wakeup_tx: async_channel::Sender<()>,
    msg_tx: async_channel::Sender<PtyMsg>,
    poller: Arc<Poller>,
    size: Arc<Mutex<(u16, u16, u16, u16)>>,
}

impl Drop for TerminalBackend {
    fn drop(&mut self) {
        let _ = self.msg_tx.try_send(PtyMsg::Shutdown);
        let _ = self.poller.notify();
    }
}

impl TerminalBackend {
    pub fn spawn(config: &Config) -> Result<Self, String> {
        let cols = config.initial_cols.max(20);
        let rows = config.initial_rows.max(5);
        let window_size = WindowSize {
            num_lines: rows,
            num_cols: cols,
            cell_width: (config.font_size * 0.6).round().max(1.0) as u16,
            cell_height: config
                .line_height
                .resolve(config.font_size * 1.15)
                .round()
                .max(1.0) as u16,
        };

        // Use alacritty_terminal's native PTY backend so ConPTY on Windows is created with
        // flags = 0 (no PSEUDOCONSOLE_RESIZE_QUIRK / INHERIT_CURSOR mismatch) and resize
        // semantics match alacritty_terminal::Term::resize exactly on every OS.
        let pty_opts = build_pty_options(config);
        let mut pty = tty::new(&pty_opts, window_size, 0)
            .map_err(|e| format!("failed to create PTY: {e}"))?;

        let poller = Arc::new(Poller::new().map_err(|e| format!("poller init failed: {e}"))?);
        let (wakeup_tx, wakeup_rx) = async_channel::bounded::<()>(1);
        let (msg_tx, msg_rx) = async_channel::unbounded::<PtyMsg>();
        let event_state = Arc::new(Mutex::new(EventState::default()));
        let child_exited = Arc::new(AtomicBool::new(false));

        let size_shared = Arc::new(Mutex::new((
            cols,
            rows,
            window_size.cell_width,
            window_size.cell_height,
        )));

        let proxy = EventProxy {
            state: event_state.clone(),
            msg_tx: msg_tx.clone(),
            poller: poller.clone(),
            wakeup_tx: wakeup_tx.clone(),
            size: size_shared.clone(),
        };

        let term_cfg = TermConfig {
            scrolling_history: config.scrollback_lines,
            ..Default::default()
        };
        let dims = TermDimensions {
            columns: cols as usize,
            screen_lines: rows as usize,
        };
        let mut term = Term::new(term_cfg, &dims, proxy);
        apply_colors_to_term(&mut term, &config.colors);
        let term = Arc::new(Mutex::new(term));

        let graphics = Arc::new(Mutex::new(KittyGraphics::new(
            config.kitty_graphics,
            config.kitty_graphics_max_bytes,
        )));

        let term_r = term.clone();
        let graphics_r = graphics.clone();
        let msg_tx_r = msg_tx.clone();
        let poller_r = poller.clone();
        let wakeup_tx_r = wakeup_tx.clone();
        let exited_r = child_exited.clone();

        let size_r = size_shared.clone();
        thread::Builder::new()
            .name("pty-io".into())
            .spawn(move || {
                let mut processor: Processor = Processor::new();
                let mut filter = ApcFilter::new();
                let mut buf = vec![0u8; READ_BUFFER_SIZE];
                let mut write_queue: VecDeque<WriteChunk> = VecDeque::new();
                let mut interest = PollEvent::readable(0);
                let poll_mode = PollMode::Level;

                if unsafe { pty.register(&poller_r, interest, poll_mode) }.is_err() {
                    exited_r.store(true, Ordering::Release);
                    let _ = wakeup_tx_r.try_send(());
                    return;
                }

                let mut events = Events::with_capacity(NonZeroUsize::new(64).unwrap());

                'event_loop: loop {
                    let timeout = processor
                        .sync_timeout()
                        .sync_timeout()
                        .map(|st| st.saturating_duration_since(Instant::now()));

                    events.clear();
                    if let Err(err) = poller_r.wait(&mut events, timeout) {
                        if err.kind() == ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }

                    // Drain pending control/input/resize messages before reading so resizes
                    // and keystrokes are serialized tightly with ConPTY/Unix PTY I/O.
                    let mut got_msg = false;
                    while let Ok(msg) = msg_rx.try_recv() {
                        got_msg = true;
                        match msg {
                            PtyMsg::Input(bytes) => {
                                if !bytes.is_empty() {
                                    write_queue.push_back(WriteChunk { bytes, written: 0 });
                                }
                            }
                            PtyMsg::Resize(ws) => {
                                pty.on_resize(ws);
                            }
                            PtyMsg::Shutdown => {
                                break 'event_loop;
                            }
                        }
                    }

                    // Flush synchronized update if it timed out.
                    if events.is_empty() && !got_msg {
                        processor.stop_sync(&mut *term_r.lock());
                        let _ = wakeup_tx_r.try_send(());
                        continue;
                    }

                    // Attempt immediate write for any queued input.
                    if !write_queue.is_empty() {
                        drain_writes(&mut pty, &mut write_queue);
                    }

                    let mut read_error = false;
                    for event in events.iter() {
                        match event.key {
                            PTY_CHILD_EVENT_TOKEN => {
                                if let Some(ChildEvent::Exited(_)) = pty.next_child_event() {
                                    // Drain remaining output before marking exited.
                                    let _ = read_pty_into_term(
                                        &mut pty,
                                        &term_r,
                                        &graphics_r,
                                        &mut processor,
                                        &mut filter,
                                        &mut buf,
                                        &msg_tx_r,
                                        &poller_r,
                                        &wakeup_tx_r,
                                        &size_r,
                                    );
                                    term_r.lock().exit();
                                    exited_r.store(true, Ordering::Release);
                                    let _ = wakeup_tx_r.try_send(());
                                    break 'event_loop;
                                }
                            }
                            PTY_READ_WRITE_TOKEN => {
                                if event.is_interrupt() {
                                    continue;
                                }
                                if event.readable
                                    && read_pty_into_term(
                                        &mut pty,
                                        &term_r,
                                        &graphics_r,
                                        &mut processor,
                                        &mut filter,
                                        &mut buf,
                                        &msg_tx_r,
                                        &poller_r,
                                        &wakeup_tx_r,
                                        &size_r,
                                    )
                                    .is_err()
                                {
                                    read_error = true;
                                }
                                if event.writable && !write_queue.is_empty() {
                                    drain_writes(&mut pty, &mut write_queue);
                                }
                            }
                            _ => {}
                        }
                    }

                    if read_error {
                        exited_r.store(true, Ordering::Release);
                        let _ = wakeup_tx_r.try_send(());
                        break;
                    }

                    // Update polling writable interest strictly when needed.
                    let needs_write = !write_queue.is_empty();
                    if needs_write != interest.writable {
                        interest.writable = needs_write;
                        let _ = pty.reregister(&poller_r, interest, poll_mode);
                    }
                }

                let _ = pty.deregister(&poller_r);
            })
            .map_err(|e| format!("failed to spawn pty-io: {e}"))?;

        Ok(Self {
            term,
            graphics,
            event_state,
            child_exited,
            wakeup_rx,
            wakeup_tx,
            msg_tx,
            poller,
            size: size_shared,
        })
    }

    pub fn write_bytes(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.msg_tx.try_send(PtyMsg::Input(bytes));
            let _ = self.poller.notify();
        }
    }

    pub fn write_str(&self, s: &str) {
        self.write_bytes(s.as_bytes().to_vec());
    }

    pub fn paste(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        if bracketed {
            let mut buf = Vec::with_capacity(text.len() + 12);
            buf.extend_from_slice(b"\x1b[200~");
            buf.extend_from_slice(text.as_bytes());
            buf.extend_from_slice(b"\x1b[201~");
            self.write_bytes(buf);
        } else {
            self.write_bytes(text.replace('\n', "\r").into_bytes());
        }
    }

    /// Returns `true` if grid dimensions actually changed and a PTY resize was issued.
    pub fn resize(&self, cols: u16, rows: u16, cell_w: u16, cell_h: u16) -> bool {
        let cols = cols.max(2);
        let rows = rows.max(2);
        let cell_w = cell_w.max(1);
        let cell_h = cell_h.max(1);

        let mut prev = self.size.lock();
        if prev.0 == cols && prev.1 == rows && prev.2 == cell_w && prev.3 == cell_h {
            return false;
        }
        let grid_changed = prev.0 != cols || prev.1 != rows;
        *prev = (cols, rows, cell_w, cell_h);
        drop(prev);

        if !grid_changed {
            return false;
        }

        let dims = TermDimensions {
            columns: cols as usize,
            screen_lines: rows as usize,
        };
        let mut term = self.term.lock();
        term.resize(dims);
        let history = term.grid().history_size();
        if term.grid().display_offset() > history {
            term.scroll_display(Scroll::Top);
        }
        drop(term);

        let _ = self.msg_tx.try_send(PtyMsg::Resize(WindowSize {
            num_lines: rows,
            num_cols: cols,
            cell_width: cell_w,
            cell_height: cell_h,
        }));
        let _ = self.poller.notify();
        let _ = self.wakeup_tx.try_send(());
        true
    }

    pub fn apply_config(&self, config: &Config) {
        let mut term = self.term.lock();
        apply_colors_to_term(&mut term, &config.colors);
        term.set_options(TermConfig {
            scrolling_history: config.scrollback_lines,
            ..Default::default()
        });
        drop(term);
        self.graphics
            .lock()
            .update_settings(config.kitty_graphics, config.kitty_graphics_max_bytes);
        let _ = self.wakeup_tx.try_send(());
    }

    /// Scrolls display by `delta` lines (positive = up into history). Returns `true` if offset changed.
    pub fn scroll_lines(&self, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        let mut term = self.term.lock();
        let before = term.grid().display_offset();
        term.scroll_display(Scroll::Delta(delta));
        let after = term.grid().display_offset();
        drop(term);
        if after != before {
            let _ = self.wakeup_tx.try_send(());
            true
        } else {
            false
        }
    }

    pub fn scroll_to_offset(&self, offset: usize) {
        let mut term = self.term.lock();
        let history = term.grid().history_size();
        let target = offset.min(history);
        let cur = term.grid().display_offset();
        let delta = target as i32 - cur as i32;
        if delta != 0 {
            term.scroll_display(Scroll::Delta(delta));
        }
    }

    pub fn start_selection(&self, point: Point, side: Side, kind: SelectionType) {
        let mut term = self.term.lock();
        term.selection = Some(Selection::new(kind, point, side));
    }

    pub fn update_selection(&self, point: Point, side: Side) {
        let mut term = self.term.lock();
        if let Some(sel) = term.selection.as_mut() {
            sel.update(point, side);
        }
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    pub fn take_title_update(&self) -> Option<Option<String>> {
        let mut st = self.event_state.lock();
        if st.title_dirty {
            st.title_dirty = false;
            Some(st.title.clone())
        } else {
            None
        }
    }

    pub fn has_exit(&self) -> bool {
        self.child_exited.load(Ordering::Acquire)
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn screen_point_to_grid(&self, col: usize, row: usize) -> Point {
        let term = self.term.lock();
        let display_offset = term.grid().display_offset() as i32;
        let max_col = term.grid().columns().saturating_sub(1);
        let max_row = term.grid().screen_lines().saturating_sub(1);
        let c = col.min(max_col);
        let r = row.min(max_row) as i32 - display_offset;
        Point::new(Line(r), Column(c))
    }

    pub fn scroll_info(&self) -> (usize, usize, usize) {
        let term = self.term.lock();
        let grid = term.grid();
        (
            grid.history_size(),
            grid.display_offset(),
            grid.screen_lines(),
        )
    }
}

fn drain_writes(pty: &mut tty::Pty, queue: &mut VecDeque<WriteChunk>) {
    while let Some(front) = queue.front_mut() {
        let remaining = &front.bytes[front.written..];
        if remaining.is_empty() {
            queue.pop_front();
            continue;
        }
        match pty.writer().write(remaining) {
            Ok(0) => break,
            Ok(n) => {
                front.written += n;
                if front.written >= front.bytes.len() {
                    queue.pop_front();
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                queue.clear();
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn read_pty_into_term(
    pty: &mut tty::Pty,
    term_r: &Arc<Mutex<Term<EventProxy>>>,
    graphics_r: &Arc<Mutex<KittyGraphics>>,
    processor: &mut Processor,
    filter: &mut ApcFilter,
    buf: &mut [u8],
    msg_tx_r: &async_channel::Sender<PtyMsg>,
    poller_r: &Arc<Poller>,
    wakeup_tx_r: &async_channel::Sender<()>,
    size_r: &Arc<Mutex<(u16, u16, u16, u16)>>,
) -> std::io::Result<()> {
    let mut processed = 0usize;

    loop {
        let n = match pty.reader().read(buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted || e.kind() == ErrorKind::WouldBlock => {
                break;
            }
            Err(e) => return Err(e),
        };

        let chunk = &buf[..n];
        let mut term_guard = term_r.lock();
        filter.process(chunk, |ev| match ev {
            ApcEvent::Data(vt_bytes) => {
                // Answer xterm `CSI 16 t` (cell pixel size query), which vte 0.15 does not emit.
                if vt_bytes.windows(5).any(|w| w == b"\x1b[16t") {
                    let (_, _, cw, ch) = *size_r.lock();
                    let resp = format!("\x1b[6;{ch};{cw}t");
                    let _ = msg_tx_r.try_send(PtyMsg::Input(resp.into_bytes()));
                    let _ = poller_r.notify();
                }
                processor.advance(&mut *term_guard, vt_bytes);
            }
            ApcEvent::Apc(apc_body) => {
                let cursor_pt = term_guard.grid().cursor.point;
                let history = term_guard.grid().history_size();
                let abs_line = (history as i32 + cursor_pt.line.0).max(0) as usize;
                let pos = CursorPos {
                    abs_line,
                    col: cursor_pt.column.0,
                };
                let outcome = graphics_r.lock().handle_apc(apc_body, pos);
                if let Some(resp) = outcome.response {
                    let _ = msg_tx_r.try_send(PtyMsg::Input(resp));
                    let _ = poller_r.notify();
                }
                if let Some(rows) = outcome.advance_cursor_rows {
                    let nl = "\r\n".repeat(rows as usize);
                    processor.advance(&mut *term_guard, nl.as_bytes());
                }
            }
        });
        drop(term_guard);

        processed += n;
        if processed >= MAX_LOCKED_READ {
            break;
        }
    }

    if processed > 0 && processor.sync_bytes_count() < processed {
        let _ = wakeup_tx_r.try_send(());
    }
    Ok(())
}

fn build_pty_options(config: &Config) -> PtyOptions {
    let shell = if let Some(prog) = &config.shell {
        Some(Shell::new(prog.clone(), config.shell_args.clone()))
    } else {
        #[cfg(target_os = "windows")]
        {
            let has_pwsh = std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).any(|d| d.join("pwsh.exe").exists()))
                .unwrap_or(false);
            let prog = if has_pwsh {
                "pwsh.exe"
            } else {
                "powershell.exe"
            };
            let mut args = vec!["-NoLogo".to_string()];
            args.extend(config.shell_args.iter().cloned());
            Some(Shell::new(prog.to_string(), args))
        }
        #[cfg(not(target_os = "windows"))]
        {
            let prog = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
            Some(Shell::new(prog, config.shell_args.clone()))
        }
    };

    let mut env = HashMap::new();
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    env.insert("TERM_PROGRAM".to_string(), "derianlokotty".to_string());

    PtyOptions {
        shell,
        working_directory: Config::home_dir(),
        drain_on_exit: true,
        env,
        #[cfg(target_os = "windows")]
        escape_args: true,
    }
}

pub fn apply_colors_to_term<T: EventListener>(term: &mut Term<T>, scheme: &ColorScheme) {
    term.set_color(
        NamedColor::Foreground as usize,
        to_term_rgb(scheme.foreground),
    );
    term.set_color(
        NamedColor::Background as usize,
        to_term_rgb(scheme.background),
    );
    term.set_color(NamedColor::Cursor as usize, to_term_rgb(scheme.cursor));
    for (i, c) in scheme.ansi.iter().enumerate() {
        term.set_color(i, to_term_rgb(*c));
    }
    for (&idx, &c) in &scheme.extended {
        term.set_color(idx as usize, to_term_rgb(c));
    }
}

#[inline]
fn to_term_rgb(c: Rgb) -> TermRgb {
    TermRgb {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

/// Resolves an alacritty `Color` into an `Rgb` using the active terminal palette + config scheme.
pub fn resolve_color(
    color: Color,
    term_colors: &alacritty_terminal::term::color::Colors,
    scheme: &ColorScheme,
) -> Rgb {
    match color {
        Color::Spec(rgb) => Rgb::new(rgb.r, rgb.g, rgb.b),
        Color::Named(named) => {
            if let Some(rgb) = term_colors[named] {
                return Rgb::new(rgb.r, rgb.g, rgb.b);
            }
            match named {
                NamedColor::Foreground | NamedColor::BrightForeground => scheme.foreground,
                NamedColor::DimForeground => dim_rgb(scheme.foreground),
                NamedColor::Background => scheme.background,
                NamedColor::Cursor => scheme.cursor,
                NamedColor::Black => scheme.ansi[0],
                NamedColor::Red => scheme.ansi[1],
                NamedColor::Green => scheme.ansi[2],
                NamedColor::Yellow => scheme.ansi[3],
                NamedColor::Blue => scheme.ansi[4],
                NamedColor::Magenta => scheme.ansi[5],
                NamedColor::Cyan => scheme.ansi[6],
                NamedColor::White => scheme.ansi[7],
                NamedColor::BrightBlack => scheme.ansi[8],
                NamedColor::BrightRed => scheme.ansi[9],
                NamedColor::BrightGreen => scheme.ansi[10],
                NamedColor::BrightYellow => scheme.ansi[11],
                NamedColor::BrightBlue => scheme.ansi[12],
                NamedColor::BrightMagenta => scheme.ansi[13],
                NamedColor::BrightCyan => scheme.ansi[14],
                NamedColor::BrightWhite => scheme.ansi[15],
                NamedColor::DimBlack => dim_rgb(scheme.ansi[0]),
                NamedColor::DimRed => dim_rgb(scheme.ansi[1]),
                NamedColor::DimGreen => dim_rgb(scheme.ansi[2]),
                NamedColor::DimYellow => dim_rgb(scheme.ansi[3]),
                NamedColor::DimBlue => dim_rgb(scheme.ansi[4]),
                NamedColor::DimMagenta => dim_rgb(scheme.ansi[5]),
                NamedColor::DimCyan => dim_rgb(scheme.ansi[6]),
                NamedColor::DimWhite => dim_rgb(scheme.ansi[7]),
            }
        }
        Color::Indexed(idx) => {
            if let Some(rgb) = term_colors[idx as usize] {
                return Rgb::new(rgb.r, rgb.g, rgb.b);
            }
            if (idx as usize) < 16 {
                return scheme.ansi[idx as usize];
            }
            if let Some(&rgb) = scheme.extended.get(&idx) {
                return rgb;
            }
            xterm_256_color(idx)
        }
    }
}

#[inline]
fn dim_rgb(c: Rgb) -> Rgb {
    Rgb::new(
        ((c.r as u16) * 2 / 3) as u8,
        ((c.g as u16) * 2 / 3) as u8,
        ((c.b as u16) * 2 / 3) as u8,
    )
}

fn xterm_256_color(idx: u8) -> Rgb {
    match idx {
        16..=231 => {
            let n = idx - 16;
            let r = n / 36;
            let g = (n % 36) / 6;
            let b = n % 6;
            let lvl = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Rgb::new(lvl(r), lvl(g), lvl(b))
        }
        232..=255 => {
            let v = 8 + (idx - 232) * 10;
            Rgb::new(v, v, v)
        }
        _ => Rgb::new(200, 200, 200),
    }
}
