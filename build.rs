fn main() {
    println!("cargo:rerun-if-changed=derianlokotty.ico");
    println!("cargo:rerun-if-changed=lokote.ico");

    #[cfg(target_os = "windows")]
    windows_icons::embed();
}

#[cfg(target_os = "windows")]
mod windows_icons {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub fn embed() {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let manifest_dir =
            PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));

        let Some(rc_exe) = find_rc_exe() else {
            println!("cargo:warning=rc.exe not found; skipping Windows icon embedding");
            return;
        };

        for (bin, ico) in [
            ("derianlokotty", "derianlokotty.ico"),
            ("lokote", "lokote.ico"),
        ] {
            let ico_path = manifest_dir.join(ico);
            if !ico_path.is_file() {
                continue;
            }
            let rc_path = out_dir.join(format!("{bin}.rc"));
            let res_path = out_dir.join(format!("{bin}.res"));
            // Escape backslashes for Windows RC syntax.
            let escaped = ico_path.to_string_lossy().replace('\\', "\\\\");
            let rc_contents = format!("1 ICON \"{escaped}\"\n");
            fs::write(&rc_path, rc_contents).expect("failed to write .rc file");

            let status = Command::new(&rc_exe)
                .args(["/nologo", "/fo"])
                .arg(&res_path)
                .arg(&rc_path)
                .status()
                .expect("failed to run rc.exe");
            assert!(status.success(), "rc.exe failed for {bin}");

            println!("cargo:rustc-link-arg-bin={bin}={}", res_path.display());
        }
    }

    fn find_rc_exe() -> Option<PathBuf> {
        // Check PATH first (e.g. inside VsDevCmd).
        if let Some(paths) = env::var_os("PATH") {
            for dir in env::split_paths(&paths) {
                let candidate = dir.join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        // Fallback: scan standard Windows Kits bin directory.
        let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
        if let Ok(entries) = fs::read_dir(kits) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("x64").join("rc.exe"))
                .filter(|p| p.is_file())
                .collect();
            versions.sort();
            return versions.pop();
        }
        None
    }
}
