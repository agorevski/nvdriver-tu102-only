//! Sysfs module-parameter reads, modprobe override detection, and idle-GPU checks.

use std::fs;
use std::io;
use std::path::Path;

pub const SYSFS_PARAMS_DIR: &str = "/sys/module/nvidia_rs/parameters";
pub const MODPROBE_DIR: &str = "/etc/modprobe.d";
/// Manual user overrides discovered in `/etc/modprobe.d/*.conf`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManualOverrides {
    /// Parameter names explicitly configured by the administrator (e.g. `"gpc_clk_offset_mhz"`).
    pub global_params: Vec<String>,
}

impl ManualOverrides {
    /// True if the administrator explicitly set `param`.
    pub fn is_locked(&self, param: &str) -> bool {
        self.global_params.iter().any(|p| p == param)
    }
}

/// Parses `options nvidia_rs ...` lines from a modprobe config snippet.
pub fn parse_modprobe_overrides(text: &str) -> ManualOverrides {
    let mut out = ManualOverrides::default();
    let mut logical = String::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(cont) = line.strip_suffix('\\') {
            logical.push_str(cont);
            logical.push(' ');
            continue;
        }
        logical.push_str(line);
        parse_modprobe_logical_line(&logical, &mut out);
        logical.clear();
    }
    if !logical.is_empty() {
        parse_modprobe_logical_line(&logical, &mut out);
    }
    out
}

fn parse_modprobe_logical_line(line: &str, out: &mut ManualOverrides) {
    let mut tokens = line.split_whitespace();
    if tokens.next() != Some("options") {
        return;
    }
    let Some(module) = tokens.next() else {
        return;
    };
    if module != "nvidia_rs" && module != "nvidia-rs" {
        return;
    }
    for tok in tokens {
        let Some((key, _)) = tok.split_once('=') else {
            continue;
        };
        if matches!(key, "gpc_clk_offset_mhz" | "mem_clk_offset_mhz")
            && !out.global_params.iter().any(|p| p == key)
        {
            out.global_params.push(key.to_string());
        }
    }
}

/// Loads all manual `nvidia_rs` parameter overrides from `modprobe_dir` (`/etc/modprobe.d`).
pub fn load_modprobe_overrides(modprobe_dir: &Path) -> ManualOverrides {
    let mut combined = ManualOverrides::default();
    let Ok(entries) = fs::read_dir(modprobe_dir) else {
        return combined;
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("conf"))
        .collect();
    paths.sort();
    for path in paths {
        if let Ok(text) = fs::read_to_string(&path) {
            let parsed = parse_modprobe_overrides(&text);
            for p in parsed.global_params {
                if !combined.global_params.iter().any(|x| x == &p) {
                    combined.global_params.push(p);
                }
            }
        }
    }
    combined
}

/// Reads a sysfs parameter string under `params_dir`, propagating I/O errors.
pub fn read_param(params_dir: &Path, name: &str) -> io::Result<String> {
    fs::read_to_string(params_dir.join(name)).map(|s| s.trim().to_string())
}

/// Identifies `nvidia-persistenced` by its resolved executable path rather than the mutable,
/// 15-character-truncated `/proc/<pid>/comm` string.
pub fn is_nvidia_persistenced(proc_pid_dir: &Path) -> bool {
    let Ok(exe) = fs::read_link(proc_pid_dir.join("exe")) else {
        return false;
    };
    let Some(exe_str) = exe.to_str() else {
        return false;
    };
    let exe_clean = exe_str.strip_suffix(" (deleted)").unwrap_or(exe_str);
    matches!(
        exe_clean,
        "/usr/bin/nvidia-persistenced"
            | "/usr/sbin/nvidia-persistenced"
            | "/bin/nvidia-persistenced"
            | "/sbin/nvidia-persistenced"
            | "/usr/local/bin/nvidia-persistenced"
            | "/usr/local/sbin/nvidia-persistenced"
    )
}

/// Scans `/proc/<pid>/fd/*` to see if any active workload process (excluding `ignore_pid`
/// and `nvidia-persistenced`) currently holds `/dev/nvidia<minor>` or
/// `/dev/nvidia-rs-rmapi-gpu<minor>` open.
///
/// Fails safe (returns `true` = busy) if `proc_root` cannot be read or any process's `fd`
/// directory is denied by permissions, so unknown process state is never treated as idle.
pub fn is_gpu_open_by_other_process(proc_root: &Path, minor: u32, ignore_pid: u32) -> bool {
    let target_compat = format!("/dev/nvidia{minor}");
    let target_native = format!("/dev/nvidia-rs-rmapi-gpu{minor}");
    let Ok(entries) = fs::read_dir(proc_root) else {
        return true;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == ignore_pid {
            continue;
        }
        // `nvidia-persistenced` holds device nodes open solely to keep driver state loaded
        // while GPUs are idle; identify it by executable path (not truncated/mutable `comm`).
        if is_nvidia_persistenced(&entry.path()) {
            continue;
        }
        let fds = match fs::read_dir(entry.path().join("fd")) {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return true,
        };
        for fd in fds.flatten() {
            let Ok(link) = fs::read_link(fd.path()) else {
                continue;
            };
            if let Some(s) = link.to_str() {
                if s == target_compat || s == target_native {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn modprobe_overrides_detect_explicit_vf_offset_settings() {
        let conf = r#"
# Admin config
options nvidia_rs runtime_engines=1 \
    gpc_clk_offset_mhz=0
options nvidia mem_clk_offset_mhz=50
"#;
        let ov = parse_modprobe_overrides(conf);
        assert!(ov.is_locked("gpc_clk_offset_mhz"));
        assert!(!ov.is_locked("mem_clk_offset_mhz"));
        assert!(!ov.is_locked("runtime_engines"));
    }

    #[test]
    fn persistenced_identified_by_exe_not_truncated_comm() {
        let base = std::env::temp_dir().join(format!(
            "nvdriver_tune_proc_test_{}",
            crate::sys::current_pid()
        ));
        let _ = fs::remove_dir_all(&base);
        let p_daemon = base.join("100");
        let p_spoof = base.join("101");
        fs::create_dir_all(p_daemon.join("fd")).unwrap();
        fs::create_dir_all(p_spoof.join("fd")).unwrap();

        // Real daemon: comm is truncated to 15 chars (`nvidia-persiste`), exe is trusted path.
        fs::write(p_daemon.join("comm"), "nvidia-persiste\n").unwrap();
        symlink("/usr/bin/nvidia-persistenced", p_daemon.join("exe")).unwrap();
        symlink("/dev/nvidia0", p_daemon.join("fd/3")).unwrap();
        assert!(!is_gpu_open_by_other_process(&base, 0, 9999));

        // Unrelated process holding `/dev/nvidia0` even if comm is spoofed -> busy!
        fs::write(p_spoof.join("comm"), "nvidia-persistenced\n").unwrap();
        symlink("/tmp/evil-workload", p_spoof.join("exe")).unwrap();
        symlink("/dev/nvidia0", p_spoof.join("fd/4")).unwrap();
        assert!(is_gpu_open_by_other_process(&base, 0, 9999));

        let _ = fs::remove_dir_all(&base);
    }
}
