use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flate2::read::ZlibDecoder;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use smallvec::smallvec;

const MAX_APC_BYTES: usize = 32 * 1024 * 1024;
const MAX_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct StoredImage {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub byte_len: usize,
}

#[derive(Clone, Debug)]
pub struct ImagePlacement {
    pub image_id: u32,
    pub placement_id: u32,
    /// Anchor line relative to terminal grid (line 0 = top of visible screen when inserted).
    /// Incremented/shifted as the terminal scrolls? Stored as (history_len + cursor_line) so
    /// scrolling smoothly carries images with their text!
    pub abs_line: usize,
    pub col: usize,
    pub cols: Option<u32>,
    pub rows: Option<u32>,
    pub x_offset: f32,
    pub y_offset: f32,
    pub z_index: i32,
}

/// Cursor position passed when processing a Kitty Graphics command.
#[derive(Clone, Copy, Debug)]
pub struct CursorPos {
    pub abs_line: usize,
    pub col: usize,
}

/// Action returned to the terminal backend after handling a Kitty Graphics APC command.
#[derive(Clone, Debug, Default)]
pub struct GraphicsOutcome {
    pub response: Option<Vec<u8>>,
    pub advance_cursor_rows: Option<u32>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub dirty: bool,
}

#[derive(Default)]
struct PendingTransfer {
    params: HashMap<u8, String>,
    payload: Vec<u8>,
}

/// Streaming Kitty Graphics Protocol store + bounded memory cache.
pub struct KittyGraphics {
    pub enabled: bool,
    pub max_bytes: usize,
    total_bytes: usize,
    next_id: u32,
    images: HashMap<u32, StoredImage>,
    lru: VecDeque<u32>,
    placements: Vec<ImagePlacement>,
    pending: Option<PendingTransfer>,
}

impl KittyGraphics {
    pub fn new(enabled: bool, max_bytes: usize) -> Self {
        Self {
            enabled,
            max_bytes,
            total_bytes: 0,
            next_id: 1,
            images: HashMap::new(),
            lru: VecDeque::new(),
            placements: Vec::new(),
            pending: None,
        }
    }

    pub fn update_settings(&mut self, enabled: bool, max_bytes: usize) {
        self.enabled = enabled;
        self.max_bytes = max_bytes;
        if !enabled {
            self.clear_all();
        } else {
            self.evict_if_needed();
        }
    }

    pub fn clear_all(&mut self) {
        self.images.clear();
        self.lru.clear();
        self.placements.clear();
        self.pending = None;
        self.total_bytes = 0;
    }

    pub fn placements(&self) -> &[ImagePlacement] {
        &self.placements
    }

    pub fn get_image(&self, id: u32) -> Option<&StoredImage> {
        self.images.get(&id)
    }

    pub fn has_placements(&self) -> bool {
        !self.placements.is_empty()
    }

    /// Processes a single raw APC body (everything between `ESC _` and `ESC \`).
    /// Returns immediately if it is not a Kitty Graphics sequence (doesn't start with `G`).
    pub fn handle_apc(&mut self, raw: &[u8], cursor: CursorPos) -> GraphicsOutcome {
        if !self.enabled || raw.first() != Some(&b'G') {
            return GraphicsOutcome::default();
        }
        let body = &raw[1..];
        let (ctrl, payload) = match memchr::memchr(b';', body) {
            Some(pos) => (&body[..pos], &body[pos + 1..]),
            None => (body, &[][..]),
        };

        let mut params = parse_params(ctrl);
        let more = params.get(&b'm').map(|s| s == "1").unwrap_or(false);

        if let Some(mut pending) = self.pending.take() {
            // Merge any repeated metadata (kitty keeps initial chunk's params).
            for (k, v) in params {
                pending.params.entry(k).or_insert(v);
            }
            if pending.payload.len().saturating_add(payload.len()) <= MAX_APC_BYTES {
                pending.payload.extend_from_slice(payload);
            }
            if more {
                self.pending = Some(pending);
                return GraphicsOutcome::default();
            }
            return self.execute_command(&pending.params, &pending.payload, cursor);
        }

        if more {
            let mut buf = Vec::with_capacity(payload.len());
            if payload.len() <= MAX_APC_BYTES {
                buf.extend_from_slice(payload);
            }
            params.remove(&b'm');
            self.pending = Some(PendingTransfer {
                params,
                payload: buf,
            });
            return GraphicsOutcome::default();
        }

        self.execute_command(&params, payload, cursor)
    }

    fn execute_command(
        &mut self,
        params: &HashMap<u8, String>,
        payload: &[u8],
        cursor: CursorPos,
    ) -> GraphicsOutcome {
        let action = params.get(&b'a').map(|s| s.as_str()).unwrap_or("t");
        let quiet = params
            .get(&b'q')
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);
        let image_id = params.get(&b'i').and_then(|s| s.parse::<u32>().ok());
        let placement_id = params
            .get(&b'p')
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);

        match action {
            "q" => {
                let id = image_id.unwrap_or(1);
                let resp = if quiet == 0 {
                    Some(format!("\x1b_Gi={id};OK\x1b\\").into_bytes())
                } else {
                    None
                };
                GraphicsOutcome {
                    response: resp,
                    ..Default::default()
                }
            }
            "d" => {
                self.handle_delete(params, cursor);
                GraphicsOutcome {
                    dirty: true,
                    ..Default::default()
                }
            }
            "p" => {
                let Some(id) = image_id else {
                    return GraphicsOutcome::default();
                };
                if !self.images.contains_key(&id) {
                    let resp = (quiet < 2)
                        .then(|| format!("\x1b_Gi={id};ENOENT:image not found\x1b\\").into_bytes());
                    return GraphicsOutcome {
                        response: resp,
                        ..Default::default()
                    };
                }
                let advance = self.place_image(id, placement_id, params, cursor);
                let resp = (quiet == 0).then(|| format!("\x1b_Gi={id};OK\x1b\\").into_bytes());
                GraphicsOutcome {
                    response: resp,
                    advance_cursor_rows: advance,
                    dirty: true,
                }
            }
            "t" | "T" => {
                let id = image_id.unwrap_or_else(|| {
                    let id = self.next_id;
                    self.next_id = self.next_id.wrapping_add(1).max(1);
                    id
                });
                match self.decode_and_store(id, params, payload) {
                    Ok(()) => {
                        let advance = if action == "T" {
                            self.place_image(id, placement_id, params, cursor)
                        } else {
                            None
                        };
                        let resp = (quiet == 0 && image_id.is_some())
                            .then(|| format!("\x1b_Gi={id};OK\x1b\\").into_bytes());
                        GraphicsOutcome {
                            response: resp,
                            advance_cursor_rows: advance,
                            dirty: action == "T",
                        }
                    }
                    Err(msg) => {
                        let resp = (quiet < 2)
                            .then(|| format!("\x1b_Gi={id};EINVAL:{msg}\x1b\\").into_bytes());
                        GraphicsOutcome {
                            response: resp,
                            ..Default::default()
                        }
                    }
                }
            }
            _ => GraphicsOutcome::default(),
        }
    }

    fn decode_and_store(
        &mut self,
        id: u32,
        params: &HashMap<u8, String>,
        payload: &[u8],
    ) -> Result<(), &'static str> {
        let medium = params.get(&b't').map(|s| s.as_str()).unwrap_or("d");
        let format = params
            .get(&b'f')
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(32);
        let compressed = params.get(&b'o').map(|s| s.as_str()) == Some("z");

        let raw_bytes = match medium {
            "d" => decode_base64_clean(payload).map_err(|_| "invalid base64")?,
            "f" | "t" => {
                let path_bytes = decode_base64_clean(payload).map_err(|_| "invalid path base64")?;
                let path_str = std::str::from_utf8(&path_bytes).map_err(|_| "invalid path utf8")?;
                let path = PathBuf::from(path_str);
                let data = fs::read(&path).map_err(|_| "failed to read image file")?;
                if medium == "t" {
                    // Only remove temp files that live inside the system temp dir and match kitty naming.
                    let tmp = std::env::temp_dir();
                    if path.starts_with(&tmp)
                        && path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.contains("tty-graphics-protocol"))
                    {
                        let _ = fs::remove_file(&path);
                    }
                }
                data
            }
            _ => return Err("unsupported transmission medium"),
        };

        let bytes = if compressed {
            let mut dec = ZlibDecoder::new(raw_bytes.as_slice()).take((MAX_DECOMPRESSED_BYTES + 1) as u64);
            let mut out = Vec::new();
            dec.read_to_end(&mut out).map_err(|_| "zlib decode failed")?;
            if out.len() > MAX_DECOMPRESSED_BYTES {
                return Err("decompressed image too large");
            }
            out
        } else {
            raw_bytes
        };

        let (mut bgra, width, height) = match format {
            100 => {
                let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                    .map_err(|_| "png decode failed")?
                    .to_rgba8();
                let (w, h) = img.dimensions();
                let mut buf = img.into_raw();
                rgba_to_bgra_in_place(&mut buf);
                (buf, w, h)
            }
            32 => {
                let w = params
                    .get(&b's')
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or("missing width")?;
                let h = params
                    .get(&b'v')
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or("missing height")?;
                let expected = (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|p| p.checked_mul(4))
                    .ok_or("dimension overflow")?;
                if bytes.len() < expected {
                    return Err("truncated rgba buffer");
                }
                let mut buf = bytes[..expected].to_vec();
                rgba_to_bgra_in_place(&mut buf);
                (buf, w, h)
            }
            24 => {
                let w = params
                    .get(&b's')
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or("missing width")?;
                let h = params
                    .get(&b'v')
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or("missing height")?;
                let expected = (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|p| p.checked_mul(3))
                    .ok_or("dimension overflow")?;
                if bytes.len() < expected {
                    return Err("truncated rgb buffer");
                }
                let mut buf = Vec::with_capacity((w as usize) * (h as usize) * 4);
                for px in bytes[..expected].chunks_exact(3) {
                    buf.push(px[2]); // B
                    buf.push(px[1]); // G
                    buf.push(px[0]); // R
                    buf.push(255);   // A
                }
                (buf, w, h)
            }
            _ => return Err("unsupported image format"),
        };

        // Optional source crop (x, y, w, h)
        let cx = params.get(&b'x').and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let cy = params.get(&b'y').and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let cw = params.get(&b'w').and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let ch = params.get(&b'h').and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);

        let (final_buf, final_w, final_h) = if cw > 0 && ch > 0 && cx < width && cy < height {
            let rw = cw.min(width - cx);
            let rh = ch.min(height - cy);
            let mut cropped = Vec::with_capacity((rw as usize) * (rh as usize) * 4);
            for row in cy..(cy + rh) {
                let start = ((row * width + cx) * 4) as usize;
                let end = start + (rw * 4) as usize;
                cropped.extend_from_slice(&bgra[start..end]);
            }
            (cropped, rw, rh)
        } else {
            (std::mem::take(&mut bgra), width, height)
        };

        if final_w == 0 || final_h == 0 {
            return Err("empty image");
        }

        let byte_len = final_buf.len();
        let img_buf = RgbaImage::from_raw(final_w, final_h, final_buf)
            .ok_or("invalid image buffer dimensions")?;
        let render_image = Arc::new(RenderImage::new(smallvec![Frame::new(img_buf)]));

        if let Some(old) = self.images.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len);
            self.lru.retain(|&x| x != id);
        }
        self.total_bytes = self.total_bytes.saturating_add(byte_len);
        self.images.insert(
            id,
            StoredImage {
                image: render_image,
                width: final_w,
                height: final_h,
                byte_len,
            },
        );
        self.lru.push_back(id);
        self.evict_if_needed();
        Ok(())
    }

    fn place_image(
        &mut self,
        id: u32,
        placement_id: u32,
        params: &HashMap<u8, String>,
        cursor: CursorPos,
    ) -> Option<u32> {
        let cols = params.get(&b'c').and_then(|s| s.parse::<u32>().ok()).filter(|&v| v > 0);
        let rows = params.get(&b'r').and_then(|s| s.parse::<u32>().ok()).filter(|&v| v > 0);
        let x_offset = params.get(&b'X').and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let y_offset = params.get(&b'Y').and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let z_index = params.get(&b'z').and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
        let no_move = params.get(&b'C').map(|s| s.as_str()) == Some("1");

        // Replace existing placement with same (id, placement_id) when placement_id > 0.
        if placement_id > 0 {
            self.placements
                .retain(|p| !(p.image_id == id && p.placement_id == placement_id));
        }

        self.placements.push(ImagePlacement {
            image_id: id,
            placement_id,
            abs_line: cursor.abs_line,
            col: cursor.col,
            cols,
            rows,
            x_offset,
            y_offset,
            z_index,
        });

        if no_move { None } else { rows }
    }

    fn handle_delete(&mut self, params: &HashMap<u8, String>, cursor: CursorPos) {
        let target = params.get(&b'd').map(|s| s.as_str()).unwrap_or("a");
        let free_data = target.chars().next().is_some_and(|c| c.is_ascii_uppercase());
        let id = params.get(&b'i').and_then(|s| s.parse::<u32>().ok());
        let pid = params.get(&b'p').and_then(|s| s.parse::<u32>().ok());
        let z = params.get(&b'z').and_then(|s| s.parse::<i32>().ok());

        match target.to_ascii_lowercase().as_str() {
            "a" => {
                self.placements.clear();
                if free_data {
                    self.images.clear();
                    self.lru.clear();
                    self.total_bytes = 0;
                }
            }
            "i" => {
                if let Some(target_id) = id {
                    self.placements.retain(|p| {
                        !(p.image_id == target_id && pid.is_none_or(|pp| p.placement_id == pp))
                    });
                    if free_data && !self.placements.iter().any(|p| p.image_id == target_id) {
                        self.remove_image(target_id);
                    }
                }
            }
            "c" => {
                self.placements
                    .retain(|p| !(p.abs_line == cursor.abs_line && p.col == cursor.col));
            }
            "z" => {
                if let Some(target_z) = z {
                    self.placements.retain(|p| p.z_index != target_z);
                }
            }
            _ => {}
        }
    }

    fn remove_image(&mut self, id: u32) {
        if let Some(old) = self.images.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len);
        }
        self.lru.retain(|&x| x != id);
        self.placements.retain(|p| p.image_id != id);
    }

    fn evict_if_needed(&mut self) {
        while self.total_bytes > self.max_bytes {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some(old) = self.images.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(old.byte_len);
            }
            self.placements.retain(|p| p.image_id != oldest);
        }
    }
}

#[inline]
fn rgba_to_bgra_in_place(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
}

fn parse_params(ctrl: &[u8]) -> HashMap<u8, String> {
    let mut map = HashMap::new();
    for pair in ctrl.split(|&b| b == b',') {
        if pair.len() >= 3 && pair[1] == b'=' {
            let key = pair[0];
            if let Ok(val) = std::str::from_utf8(&pair[2..]) {
                map.insert(key, val.to_string());
            }
        }
    }
    map
}

fn decode_base64_clean(input: &[u8]) -> Result<Vec<u8>, base64::DecodeError> {
    if input.iter().all(|b| !b.is_ascii_whitespace()) {
        return BASE64.decode(input);
    }
    let clean: Vec<u8> = input
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    BASE64.decode(clean)
}

/// Zero-overhead streaming filter that extracts APC sequences (`ESC _ ... ESC \` or `BEL`)
/// from the PTY byte stream without copying normal terminal output.
pub enum ApcEvent<'a> {
    Data(&'a [u8]),
    Apc(&'a [u8]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Normal,
    Esc,
    Apc,
    ApcEsc,
}

pub struct ApcFilter {
    state: ScanState,
    buf: Vec<u8>,
}

impl Default for ApcFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl ApcFilter {
    pub fn new() -> Self {
        Self {
            state: ScanState::Normal,
            buf: Vec::new(),
        }
    }

    /// Streams `input` chunks as `ApcEvent::Data` (normal VT bytes) and `ApcEvent::Apc` (extracted APC body).
    pub fn process(&mut self, input: &[u8], mut on_event: impl FnMut(ApcEvent<'_>)) {
        let mut i = 0;
        let mut data_start = 0;

        while i < input.len() {
            match self.state {
                ScanState::Normal => {
                    if let Some(rel) = memchr::memchr(0x1b, &input[i..]) {
                        let pos = i + rel;
                        // Peek next byte to stay fast for CSI/OSC/SGR escapes!
                        if pos + 1 < input.len() {
                            if input[pos + 1] == b'_' {
                                if pos > data_start {
                                    on_event(ApcEvent::Data(&input[data_start..pos]));
                                }
                                self.buf.clear();
                                self.state = ScanState::Apc;
                                i = pos + 2;
                                data_start = i;
                            } else {
                                // Normal escape (CSI, OSC, etc.): keep scanning with zero copy.
                                i = pos + 1;
                            }
                        } else {
                            // ESC at end of chunk: hold it briefly in case next chunk starts with `_`.
                            if pos > data_start {
                                on_event(ApcEvent::Data(&input[data_start..pos]));
                            }
                            self.state = ScanState::Esc;
                            i = pos + 1;
                            data_start = i;
                        }
                    } else {
                        break;
                    }
                }
                ScanState::Esc => {
                    if input[i] == b'_' {
                        self.buf.clear();
                        self.state = ScanState::Apc;
                        i += 1;
                        data_start = i;
                    } else {
                        on_event(ApcEvent::Data(&[0x1b]));
                        self.state = ScanState::Normal;
                        data_start = i;
                    }
                }
                ScanState::Apc => {
                    let rest = &input[i..];
                    let esc_pos = memchr::memchr(0x1b, rest);
                    let bel_pos = memchr::memchr(0x07, rest);
                    match (esc_pos, bel_pos) {
                        (Some(e), Some(b)) if b < e => {
                            append_capped(&mut self.buf, &rest[..b]);
                            on_event(ApcEvent::Apc(&self.buf));
                            self.buf.clear();
                            self.state = ScanState::Normal;
                            i += b + 1;
                            data_start = i;
                        }
                        (Some(e), _) => {
                            append_capped(&mut self.buf, &rest[..e]);
                            self.state = ScanState::ApcEsc;
                            i += e + 1;
                            data_start = i;
                        }
                        (None, Some(b)) => {
                            append_capped(&mut self.buf, &rest[..b]);
                            on_event(ApcEvent::Apc(&self.buf));
                            self.buf.clear();
                            self.state = ScanState::Normal;
                            i += b + 1;
                            data_start = i;
                        }
                        (None, None) => {
                            append_capped(&mut self.buf, rest);
                            i = input.len();
                            data_start = i;
                        }
                    }
                }
                ScanState::ApcEsc => {
                    if input[i] == b'\\' {
                        on_event(ApcEvent::Apc(&self.buf));
                        self.buf.clear();
                        self.state = ScanState::Normal;
                        i += 1;
                        data_start = i;
                    } else {
                        append_capped(&mut self.buf, &[0x1b, input[i]]);
                        self.state = ScanState::Apc;
                        i += 1;
                        data_start = i;
                    }
                }
            }
        }

        if self.state == ScanState::Normal && data_start < input.len() {
            on_event(ApcEvent::Data(&input[data_start..]));
        }
    }
}

#[inline]
fn append_capped(buf: &mut Vec<u8>, chunk: &[u8]) {
    let remaining = MAX_APC_BYTES.saturating_sub(buf.len());
    if remaining > 0 {
        let n = chunk.len().min(remaining);
        buf.extend_from_slice(&chunk[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apc_filter_passthrough_and_split() {
        let mut filter = ApcFilter::new();
        let mut data = Vec::new();
        let mut apcs = Vec::new();

        filter.process(b"hello \x1b[31mred\x1b[0m \x1b_Gi=1,a=q;", |ev| match ev {
            ApcEvent::Data(d) => data.extend_from_slice(d),
            ApcEvent::Apc(a) => apcs.push(a.to_vec()),
        });
        filter.process(b"\x1b\\ world\x1b", |ev| match ev {
            ApcEvent::Data(d) => data.extend_from_slice(d),
            ApcEvent::Apc(a) => apcs.push(a.to_vec()),
        });
        filter.process(b"_Gi=2;OK\x07!", |ev| match ev {
            ApcEvent::Data(d) => data.extend_from_slice(d),
            ApcEvent::Apc(a) => apcs.push(a.to_vec()),
        });

        assert_eq!(data, b"hello \x1b[31mred\x1b[0m  world!");
        assert_eq!(apcs, vec![b"Gi=1,a=q;".to_vec(), b"Gi=2;OK".to_vec()]);
    }

    #[test]
    fn kitty_query_and_rgba_store() {
        let mut kg = KittyGraphics::new(true, 1024 * 1024);
        let q = kg.handle_apc(b"Gi=42,a=q,s=1,v=1,f=32;AAAA", CursorPos { abs_line: 0, col: 0 });
        assert_eq!(q.response.as_deref(), Some(&b"\x1b_Gi=42;OK\x1b\\"[..]));

        let b64 = BASE64.encode([255u8, 0, 128, 255]);
        let cmd = format!("Gi=7,a=T,f=32,s=1,v=1,c=2,r=3;{b64}");
        let res = kg.handle_apc(cmd.as_bytes(), CursorPos { abs_line: 5, col: 2 });
        assert!(res.dirty);
        assert_eq!(res.advance_cursor_rows, Some(3));
        assert!(kg.get_image(7).is_some());
        assert_eq!(kg.placements().len(), 1);
    }
}
