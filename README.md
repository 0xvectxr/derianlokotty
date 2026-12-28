# derianlokotty

A light, GPU-accelerated terminal emulator written in Rust using [GPUI](https://gpui.rs) and `alacritty_terminal` (including its native PTY backend), inspired by [kitty](https://github.com/kovidgoyal/kitty) and [WezTerm](https://wezterm.org/).
## Preview
![screenshot](https://github.com/0xvectxr/derianlokotty/blob/main/assets/preview.png?raw=true)
## Features

- **GPUI GPU rendering** (Direct3D 11 on Windows, Metal on macOS, Vulkan/wgpu on Linux)
- **Fast VT engine & PTY I/O**: dedicated reader/writer threads, coalesced frame wakeups, merged cell background quads, and coalesced `TextRun` shaping
- **Kitty-style config with `include` support** and automatic hot-reload (plus `Ctrl+Shift+R` / `Cmd+R`)
- **Full colorscheme customization**: `foreground`, `background`, `cursor`, `cursor_text_color`, `selection_*`, `color0`–`color255`, scrollbar colors
- **Typography**: font family (plus bold/italic/bold-italic overrides), font size, font weight, bold font weight, line height, and cell width (`scale`, `%`, or `px`)
- **Builtin pixel-snapped vector glyphs**: Box Drawing (`U+2500..=U+257F`), Block Elements (`U+2580..=U+259F`), Braille (`U+2800..=U+28FF`), Powerline (`U+E0B0..=U+E0BF`)
- **Full-color emoji** via platform emoji font fallback (toggleable with `color_emoji`)
- **Cursor**: `block`, `beam`, `underline`, color, thickness, and blink interval
- **Opacity & blur**: `background_opacity` with `blur_mode`: `none`, `acrylic`, or `kawase` (via native OS backdrop vibrancy — on Windows 11, `acrylic` uses `DWMSBT_TRANSIENTWINDOW` and `kawase` uses untinted `ACCENT_ENABLE_ACRYLICBLURBEHIND` since Windows has no native Dual-Kawase compositor API; on Linux/Wayland/X11 it requests compositor blur)
- **Padding**: single value, `vertical horizontal`, or `top right bottom left`
- **Window decorations**: `NONE`, `TITLE`, `RESIZE`, `INTEGRATED_BUTTONS` (combinable with `|`)
- **Configurable scrollbar**: `always`, `auto`, or `never` (with drag-to-scroll and track-click support for systems without a scroll wheel), plus `Shift+PageUp` / `Shift+PageDown`
- **Default shell** override (`shell` and `shell_args`, with `%VAR%`, `$VAR`, and `~` expansion)
- **Terminal pane multiplexing (windows/splits & tabs)**: automatic tiling layouts (`tall`, `fat`, `grid`, `horizontal`, `vertical`, `stack`), active/inactive pane borders, optional gaps, zoom, and an auto-hiding clickable tab bar
- **Kitty Graphics Protocol (`icat`)**: zero-copy APC stream filter supporting `a=q`, `a=t`, `a=T`, `a=p`, `a=d`, chunked transfers (`m=1`), RGB/RGBA/PNG, zlib (`o=z`), direct/file/temp mediums (`t=d/f/t`), cropping, z-index layering, and LRU memory eviction. Toggle off with `kitty_graphics no`. *(On Windows, inbox `kernel32.dll` ConPTY currently strips `ESC _ ... ESC \` APC sequences before they reach the terminal; place an APC-capable `conpty.dll` + `OpenConsole.exe` next to `derianlokotty.exe` or run on Linux/macOS for full Kitty graphics support.)*

## Config Location

Created automatically with defaults on first launch:

- **Windows**: `%USERPROFILE%\.config\derianlokotty\derian.conf`
- **macOS / Linux**: `~/.config/derianlokotty/derian.conf` (or `$XDG_CONFIG_HOME/derianlokotty/derian.conf` if it exists)

Import another `.conf` (such as a separate colorscheme file):

```conf
include ./themes/catppuccin-mocha.conf
```

## Shortcuts

- **Copy**: `Ctrl+Shift+C` (`Cmd+C` on macOS) or right-click with active selection
- **Paste**: `Ctrl+Shift+V` (`Cmd+V` on macOS), middle-click, or right-click without selection
- **Reload config**: `Ctrl+Shift+R` (`Cmd+R` on macOS)
- **Font zoom**: `Ctrl+=` / `Ctrl+-` / `Ctrl+0` (`Cmd` on macOS)
- **Scrollback**: Mouse wheel, draggable scrollbar, or `Shift+PageUp` / `Shift+PageDown`

### Multiplexing

- **New pane (split)**: `Ctrl+Shift+Enter` (`Cmd+Enter` on macOS)
- **Close active pane**: `Ctrl+Shift+W` (`Cmd+W` on macOS)
- **Focus pane (directional)**: `Ctrl+Shift+H/J/K/L` or `Ctrl+Shift+Left/Down/Up/Right`
- **Swap pane forward / backward**: `Ctrl+Shift+F` / `Ctrl+Shift+B`
- **Cycle layout** (`tall`/`fat`/`grid`/`horizontal`/`vertical`/`stack`): `Ctrl+Shift+Space` (or click the layout badge)
- **Toggle zoom (`stack`)**: `Ctrl+Shift+Z`
- **Resize split bias**: `Ctrl+Shift+Alt+H/J/K/L` or `Ctrl+Shift+Alt+Arrow`
- **New tab / close tab**: `Ctrl+Shift+T` / `Ctrl+Shift+Q`
- **Next / previous tab**: `Ctrl+Tab` / `Ctrl+Shift+Tab`
- **Jump to tab 1–9**: `Ctrl+Alt+1`–`9`

## lokote (kitten-inspired CLI)

`lokote` is built alongside `derianlokotty` to update themes, fonts, and config keys directly in `derian.conf` (changes hot-reload live in open windows):

```sh
lokote themes                          # list built-in and user themes
lokote themes catppuccin-mocha         # apply a built-in theme (or path / themes/<name>.conf)
lokote fonts --filter mono             # list installed fonts
lokote fonts "Cascadia Mono" --size 13 --weight 400
lokote set background_opacity 0.9
lokote path                            # print active derian.conf path
```

## Build & Run

```sh
cargo test
cargo build --release
```

## Windows Setup Wizard

Generates `dist/derianlokotty-setup-<version>-x64.exe` (installs `derianlokotty.exe` + `lokote.exe`, adds to `PATH`, registers Start Menu/Desktop shortcuts, optional Explorer context menu, and a full Add/Remove Programs uninstaller):

```powershell
# Install Inno Setup 6 once (or pass -InstallInnoSetup)
winget install --id JRSoftware.InnoSetup -e

# Build binaries + setup wizard
.\scripts\build-installer.ps1

# Or reuse existing target\release binaries
.\scripts\build-installer.ps1 -SkipBuild

# Or create a portable zip as well
.\scripts\build-installer.ps1 -SkipBuild -PortableZip
```
