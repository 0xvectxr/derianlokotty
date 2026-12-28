#![allow(dead_code)]

#[path = "../config.rs"]
mod config;
#[path = "../layout.rs"]
mod layout;
#[path = "../themes.rs"]
mod themes;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use config::Config;
use themes::{BUILTIN_THEMES, find_builtin};

const THEME_START: &str = "# BEGIN_LOKOTE_THEME";
const THEME_END: &str = "# END_LOKOTE_THEME";
const FONT_START: &str = "# BEGIN_LOKOTE_FONT";
const FONT_END: &str = "# END_LOKOTE_FONT";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        print_help();
        return;
    };

    let res = match cmd {
        "themes" | "theme" => cmd_themes(&args[1..]),
        "fonts" | "font" | "choose-fonts" => cmd_fonts(&args[1..]),
        "set" => cmd_set(&args[1..]),
        "path" => {
            println!("{}", Config::config_path().display());
            Ok(())
        }
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!(
            "unknown subcommand '{other}'. Run `lokote help` for usage."
        )),
    };

    if let Err(err) = res {
        eprintln!("lokote: {err}");
        std::process::exit(1);
    }
}

fn print_help() {
    println!(
        r#"lokote — companion CLI for derianlokotty (inspired by kitty's kitten)

USAGE:
    lokote themes                       List built-in and user themes
    lokote themes <name|file.conf>      Apply a theme into derian.conf
    lokote fonts [--filter <text>]      List installed system fonts
    lokote fonts <family> [options]     Set font options in derian.conf
        --size <pt>                     Set font_size
        --weight <100..900|name>        Set font_weight
        --line-height <val>             Set line_height (e.g. 1.15 or 18px)
        --cell-width <val>              Set cell_width (e.g. 1.0 or 100%)
    lokote set <key> <value...>         Set or update any key in derian.conf
    lokote path                         Print the active derian.conf path

Changes are written directly to derian.conf and hot-reloaded live by running
derianlokotty windows."#
    );
}

fn ensure_config_file() -> Result<PathBuf, String> {
    let path = Config::config_path();
    Config::write_default_if_missing(&path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create config directory {}: {e}", parent.display()))?;
    }
    Ok(path)
}

fn cmd_themes(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args[0] == "list" || args[0] == "--list" {
        let cfg_path = Config::config_path();
        let themes_dir = cfg_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("themes");
        println!("Built-in themes:");
        for t in BUILTIN_THEMES {
            println!("  {}", t.name);
        }
        if themes_dir.is_dir() {
            let mut custom = Vec::new();
            if let Ok(entries) = fs::read_dir(&themes_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().is_some_and(|e| e == "conf")
                        && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                    {
                        custom.push(stem.to_string());
                    }
                }
            }
            if !custom.is_empty() {
                custom.sort();
                println!("\nUser themes ({}):", themes_dir.display());
                for name in custom {
                    println!("  {name}");
                }
            }
        }
        return Ok(());
    }

    let cfg_path = ensure_config_file()?;
    let themes_dir = cfg_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("themes");

    let name = args.join(" ");
    let (label, content) = if let Some(builtin) = find_builtin(&name) {
        (builtin.name.to_string(), builtin.conf.to_string())
    } else {
        // Check direct path first, then <config_dir>/themes/<name>[.conf].
        let direct = PathBuf::from(&name);
        let in_dir = themes_dir.join(&name);
        let in_dir_ext = themes_dir.join(format!("{name}.conf"));
        let target = if direct.is_file() {
            direct
        } else if in_dir.is_file() {
            in_dir
        } else if in_dir_ext.is_file() {
            in_dir_ext
        } else {
            return Err(format!(
                "theme '{name}' not found. Run `lokote themes` to list available themes."
            ));
        };
        let text = fs::read_to_string(&target)
            .map_err(|e| format!("failed to read theme {}: {e}", target.display()))?;
        let trimmed = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n");
        (target.display().to_string(), trimmed)
    };

    let block = format!("{THEME_START}\n# theme: {label}\n{content}\n{THEME_END}");
    replace_or_append_block(&cfg_path, THEME_START, THEME_END, &block)?;
    println!("Applied theme '{label}' to {}", cfg_path.display());
    Ok(())
}

fn cmd_fonts(args: &[String]) -> Result<(), String> {
    if args.is_empty()
        || args[0] == "list"
        || args[0] == "--list"
        || args[0] == "--filter"
    {
        let filter = if args.first().map(|s| s.as_str()) == Some("--filter") {
            args.get(1).map(|s| s.to_ascii_lowercase())
        } else {
            None
        };
        let fonts = list_system_fonts();
        let mut shown = 0usize;
        for f in &fonts {
            if let Some(ref pat) = filter
                && !f.to_ascii_lowercase().contains(pat)
            {
                continue;
            }
            println!("{f}");
            shown += 1;
        }
        if shown == 0 {
            println!("(no matching fonts found)");
        }
        return Ok(());
    }

    let mut family_parts = Vec::new();
    let mut size: Option<String> = None;
    let mut weight: Option<String> = None;
    let mut line_height: Option<String> = None;
    let mut cell_width: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--size" | "-s" => {
                size = Some(
                    args.get(i + 1)
                        .ok_or("missing value for --size")?
                        .clone(),
                );
                i += 2;
            }
            "--weight" | "-w" => {
                weight = Some(
                    args.get(i + 1)
                        .ok_or("missing value for --weight")?
                        .clone(),
                );
                i += 2;
            }
            "--line-height" => {
                line_height = Some(
                    args.get(i + 1)
                        .ok_or("missing value for --line-height")?
                        .clone(),
                );
                i += 2;
            }
            "--cell-width" => {
                cell_width = Some(
                    args.get(i + 1)
                        .ok_or("missing value for --cell-width")?
                        .clone(),
                );
                i += 2;
            }
            other => {
                family_parts.push(other.to_string());
                i += 1;
            }
        }
    }

    let family = family_parts.join(" ");
    let mut lines = Vec::new();
    if !family.is_empty() {
        let formatted = if family.contains(' ') {
            format!("\"{family}\"")
        } else {
            family.clone()
        };
        lines.push(format!("font_family {formatted}"));
    }
    if let Some(v) = size {
        v.parse::<f32>()
            .map_err(|_| format!("invalid font_size '{v}'"))?;
        lines.push(format!("font_size {v}"));
    }
    if let Some(v) = weight {
        lines.push(format!("font_weight {v}"));
    }
    if let Some(v) = line_height {
        lines.push(format!("line_height {v}"));
    }
    if let Some(v) = cell_width {
        lines.push(format!("cell_width {v}"));
    }
    if lines.is_empty() {
        return Err("nothing to update; specify a font family or flags.".to_string());
    }

    let cfg_path = ensure_config_file()?;
    let block = format!("{FONT_START}\n{}\n{FONT_END}", lines.join("\n"));
    replace_or_append_block(&cfg_path, FONT_START, FONT_END, &block)?;
    println!("Updated font settings in {}", cfg_path.display());
    Ok(())
}

fn cmd_set(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: lokote set <key> <value...>".to_string());
    }
    let key = &args[0];
    let val = args[1..].join(" ");
    let cfg_path = ensure_config_file()?;
    set_config_key(&cfg_path, key, &val)?;
    println!("Set `{key} {val}` in {}", cfg_path.display());
    Ok(())
}

fn replace_or_append_block(
    path: &Path,
    start_marker: &str,
    end_marker: &str,
    block: &str,
) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let updated = if let (Some(start), Some(end_rel)) = (
        existing.find(start_marker),
        existing.find(end_marker),
    ) && end_rel >= start
    {
        let end = end_rel + end_marker.len();
        format!("{}{}{}", &existing[..start], block, &existing[end..])
    } else {
        let sep = if existing.is_empty() || existing.ends_with("\n\n") {
            ""
        } else if existing.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        format!("{existing}{sep}{block}\n")
    };

    fs::write(path, updated).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn set_config_key(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut found = false;
    let mut out_lines = Vec::new();
    for line in existing.lines() {
        let trimmed = line.trim_start();
        if !trimmed.starts_with('#')
            && trimmed
                .split_whitespace()
                .next()
                .is_some_and(|k| k == key)
        {
            if !found {
                out_lines.push(format!("{key} {value}"));
                found = true;
            }
            continue;
        }
        out_lines.push(line.to_string());
    }
    if !found {
        if !out_lines.last().is_some_and(|l| l.is_empty()) {
            out_lines.push(String::new());
        }
        out_lines.push(format!("{key} {value}"));
    }
    let mut output = out_lines.join("\n");
    output.push('\n');
    fs::write(path, output).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn list_system_fonts() -> Vec<String> {
    let mut names = Vec::new();

    #[cfg(target_os = "windows")]
    {
        use std::process::Command;
        for key in [
            r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
            r"HKCU\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
        ] {
            if let Ok(out) = Command::new("reg").args(["query", key]).output()
                && out.status.success()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some((raw_name, _)) = line.split_once("REG_SZ") {
                        let cleaned = normalize_win_font_family(raw_name);
                        if !cleaned.is_empty() {
                            names.push(cleaned);
                        }
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        if let Ok(out) = Command::new("sh")
            .args([
                "-c",
                "system_profiler SPFontsDataType 2>/dev/null | awk -F': ' '/Family:/{print $2}'",
            ])
            .output()
            && out.status.success()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let s = line.trim();
                if !s.is_empty() {
                    names.push(s.to_string());
                }
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        use std::process::Command;
        if let Ok(out) = Command::new("fc-list").args([":", "family"]).output()
            && out.status.success()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                for fam in line.split(',') {
                    let s = fam.trim();
                    if !s.is_empty() {
                        names.push(s.to_string());
                    }
                }
            }
        }
    }

    names.sort_by_key(|a| a.to_ascii_lowercase());
    names.dedup();
    names
}

#[cfg(target_os = "windows")]
fn normalize_win_font_family(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_end_matches(" (TrueType)")
        .trim_end_matches(" (OpenType)")
        .trim_end_matches(" (All res)")
        .trim()
        .to_string();
    const STYLE_SUFFIXES: &[&str] = &[
        " Bold Italic",
        " SemiBold Italic",
        " ExtraBold Italic",
        " ExtraLight Italic",
        " SemiLight Italic",
        " Medium Italic",
        " Light Italic",
        " Thin Italic",
        " Black Italic",
        " Regular",
        " Bold",
        " Italic",
        " Oblique",
        " Medium",
        " SemiBold",
        " ExtraBold",
        " ExtraLight",
        " SemiLight",
        " Light",
        " Thin",
        " Black",
        " Heavy",
    ];
    for suf in STYLE_SUFFIXES {
        if s.len() > suf.len() && s.ends_with(suf) {
            s.truncate(s.len() - suf.len());
            break;
        }
    }
    s.trim().to_string()
}
