//! First-run setup and installation helpers (Stage 5): detect Python, GPU
//! and the speech model; provision the speech engine on request; optional
//! launch at sign-in (HKCU Run value, removed again when turned off).

use serde::Serialize;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize)]
pub struct SetupInfo {
    pub version: String,
    /// "3.12.10" when a usable Python 3.11+ was found.
    pub python: Option<String>,
    pub nvidia_gpu: Option<String>,
    pub engine_provisioned: bool,
    pub dev_engine: bool,
    pub model_present: bool,
    pub source_bundled: bool,
    pub autostart: bool,
}

fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn python_version() -> Option<String> {
    // ZENO's own per-user Python (installed by setup when none was found).
    if let Some(own) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("ZENO\\python\\python.exe")).filter(|p| p.is_file()) {
        let mut c = Command::new(&own);
        c.args(["-c", "import sys; print('%d.%d.%d' % sys.version_info[:3])"]).stdin(Stdio::null());
        if let Ok(o) = no_window(&mut c).output() {
            if o.status.success() {
                return Some(String::from_utf8_lossy(&o.stdout).trim().to_string());
            }
        }
    }
    for (exe, args) in [("py", vec!["-3"]), ("python", vec![])] {
        let mut c = Command::new(exe);
        c.args(&args).args(["-c", "import sys; print('%d.%d.%d' % sys.version_info[:3])"]).stdin(Stdio::null()).stderr(Stdio::null());
        if let Ok(o) = no_window(&mut c).output() {
            let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let mut it = v.split('.').filter_map(|p| p.parse::<u32>().ok());
            if let (Some(3), Some(minor)) = (it.next(), it.next()) {
                if minor >= 11 {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn nvidia_gpu() -> Option<String> {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    let smi = root.join("System32").join("nvidia-smi.exe");
    if !smi.exists() {
        return None;
    }
    let mut c = Command::new(smi);
    c.args(["--query-gpu=name", "--format=csv,noheader"]).stdin(Stdio::null()).stderr(Stdio::null());
    let o = no_window(&mut c).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn model_present() -> bool {
    let Some(base) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return false };
    ["small", "base", "tiny"].iter().any(|m| base.join("ZENO").join("models").join(format!("faster-whisper-{m}")).join("model.bin").exists())
}

pub fn bundled_source(resource_dir: Option<&Path>) -> Option<PathBuf> {
    let d = resource_dir?.join("assistant");
    d.join("pyproject.toml").exists().then_some(d)
}

pub fn bundled_script(resource_dir: Option<&Path>) -> Option<PathBuf> {
    let s = resource_dir?.join("scripts").join("provision-assistant.ps1");
    s.exists().then_some(s)
}

pub fn info(resource_dir: Option<&Path>, version: &str) -> SetupInfo {
    SetupInfo {
        version: version.to_string(),
        python: python_version(),
        nvidia_gpu: nvidia_gpu(),
        engine_provisioned: crate::sidecar::provisioned_python().map(|p| p.exists()).unwrap_or(false),
        dev_engine: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../workers/assistant/.venv/Scripts/python.exe").exists(),
        model_present: model_present(),
        source_bundled: bundled_source(resource_dir).is_some(),
        autostart: autostart_enabled(),
    }
}

/// ZENO's Tamil voice for an already set-up speech engine.
pub fn tamil_voice(resource_dir: Option<&Path>, on_line: impl FnMut(String)) -> Result<(), String> {
    let script = bundled_script(resource_dir).ok_or("the setup script is missing from this installation (use Repair in Apps > Installed apps)")?;
    let source = bundled_source(resource_dir).ok_or("the speech engine source is missing from this installation")?;
    run_script(&script, |c| {
        c.arg("-Source").arg(&source).arg("-TamilVoiceOnly");
    }, on_line)
}

/// Run the bundled provisioning script; `on_line` gets each progress line.
/// Returns Ok on exit code 0. Only validated switches are passed.
pub fn provision(resource_dir: Option<&Path>, gpu: bool, download_model: bool, model: &str, install_python: bool, on_line: impl FnMut(String)) -> Result<(), String> {
    let script = bundled_script(resource_dir).ok_or("the setup script is missing from this installation (use Repair in Apps > Installed apps)")?;
    let source = bundled_source(resource_dir).ok_or("the speech engine source is missing from this installation")?;
    run_script(&script, |cmd| {
        cmd.arg("-Source").arg(&source);
        if gpu {
            cmd.arg("-Gpu");
        }
        if download_model {
            cmd.arg("-DownloadModel");
        }
        if matches!(model, "small" | "base" | "tiny") {
            cmd.arg("-Model").arg(model);
        }
        if install_python {
            cmd.arg("-InstallPython");
        }
    }, on_line)
}

fn run_script(script: &Path, args: impl FnOnce(&mut Command), mut on_line: impl FnMut(String)) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    let ps = root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let mut cmd = Command::new(ps);
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(script);
    args(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = no_window(&mut cmd).spawn().map_err(|e| format!("could not start the setup: {e}"))?;
    let err = child.stderr.take().map(|e| std::thread::spawn(move || BufReader::new(e).lines().map_while(Result::ok).collect::<Vec<_>>().join("\n")));
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let l = line.trim();
            if let Some(step) = l.strip_prefix("ZENO-STEP ") {
                on_line(step.to_string());
            } else if l.starts_with("Downloading ") || l.starts_with("Successfully installed") || l.starts_with("Collecting ") {
                on_line(l.chars().take(140).collect());
            }
        }
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    let stderr = err.and_then(|h| h.join().ok()).unwrap_or_default();
    if st.success() {
        Ok(())
    } else {
        let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("setup failed").trim().to_string();
        Err(last.chars().take(300).collect())
    }
}

// ---------------------------------------------------------------- autostart

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "ZENO";

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut size = 0u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(RUN_VALUE), RRF_RT_REG_SZ, None, None, Some(&mut size)).is_ok() }
}

/// Start ZENO minimized to the tray at sign-in (user's own Run key only).
#[cfg(windows)]
pub fn set_autostart(on: bool) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
    unsafe {
        if !on {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(RUN_VALUE));
            return if r.is_ok() || !autostart_enabled() { Ok(()) } else { Err(format!("could not remove the startup entry ({})", r.0)) };
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmdline = format!("\"{}\" --minimized", exe.display());
        let mut key = HKEY::default();
        let r = RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None);
        if r.is_err() {
            return Err(format!("could not open the startup key ({})", r.0));
        }
        let wide: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let r = RegSetValueExW(key, &HSTRING::from(RUN_VALUE), None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
        if r.is_err() {
            return Err(format!("could not write the startup entry ({})", r.0));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_autostart(_: bool) -> Result<(), String> {
    Err("Windows only".into())
}
