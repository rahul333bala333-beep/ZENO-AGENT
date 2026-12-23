//! Windows system adapters: default audio endpoint volume (Core Audio),
//! the current media session (GlobalSystemMediaTransportControls), laptop
//! panel brightness (WMI), CPU / memory / disk / battery / process sampling,
//! GPU telemetry from nvidia-smi when present, and the Recycle Bin.

use super::desktop::*;
use super::AdapterError;
use crate::cancel::CancelToken;
use std::path::PathBuf;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn err(ctx: &str, e: windows::core::Error) -> AdapterError {
    AdapterError::Other(format!("{ctx}: {}", e.message()))
}

// ------------------------------------------------------------------ audio

fn endpoint() -> Result<(String, IAudioEndpointVolume), AdapterError> {
    com();
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| err("audio devices", e))?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| AdapterError::Other("no default audio output device".into()))?;
        let name = dev
            .OpenPropertyStore(STGM_READ)
            .and_then(|ps| ps.GetValue(&windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName))
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "default output".into());
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).map_err(|e| err("volume control", e))?;
        Ok((name, vol))
    }
}

pub fn audio_state() -> Result<AudioState, AdapterError> {
    let (device, vol) = endpoint()?;
    unsafe {
        let level = vol.GetMasterVolumeLevelScalar().map_err(|e| err("read volume", e))?;
        let muted = vol.GetMute().map_err(|e| err("read mute", e))?.as_bool();
        Ok(AudioState { device, volume: (level * 100.0).round() as u32, muted })
    }
}

pub fn set_volume(percent: u32) -> Result<AudioState, AdapterError> {
    let (_, vol) = endpoint()?;
    unsafe {
        vol.SetMasterVolumeLevelScalar(percent.min(100) as f32 / 100.0, std::ptr::null()).map_err(|e| err("set volume", e))?;
    }
    std::thread::sleep(Duration::from_millis(60));
    audio_state()
}

pub fn set_mute(mute: bool) -> Result<AudioState, AdapterError> {
    let (_, vol) = endpoint()?;
    unsafe {
        vol.SetMute(mute, std::ptr::null()).map_err(|e| err("set mute", e))?;
    }
    std::thread::sleep(Duration::from_millis(60));
    audio_state()
}

/// Active playback devices, the default one marked.
pub fn audio_outputs() -> Result<Vec<AudioOutput>, AdapterError> {
    audio_devices(false)
}

pub fn audio_devices(capture: bool) -> Result<Vec<AudioOutput>, AdapterError> {
    use windows::Win32::Media::Audio::{eCapture, IMMDevice, DEVICE_STATE_ACTIVE};
    com();
    let flow = if capture { eCapture } else { eRender };
    unsafe {
        let id_of = |d: &IMMDevice| -> Option<String> {
            let p = d.GetId().ok()?;
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        };
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| err("audio devices", e))?;
        let default = en.GetDefaultAudioEndpoint(flow, eConsole).ok().and_then(|d| id_of(&d));
        let all = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE).map_err(|e| err("audio devices", e))?;
        let mut out = Vec::new();
        for i in 0..all.GetCount().map_err(|e| err("audio devices", e))? {
            let Ok(d) = all.Item(i) else { continue };
            let Some(id) = id_of(&d) else { continue };
            let name = d
                .OpenPropertyStore(STGM_READ)
                .and_then(|ps| ps.GetValue(&windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName))
                .map(|v| v.to_string())
                .unwrap_or_else(|_| "Audio device".into());
            out.push(AudioOutput { default: default.as_deref() == Some(id.as_str()), id, name });
        }
        Ok(out)
    }
}

/// Windows has no documented call to change the default playback device; its
/// own Sound page uses the `IPolicyConfig` COM object, and so does this. The
/// result counts only if the documented API then reports the new default.
pub fn set_audio_output(id: &str) -> Result<Vec<AudioOutput>, AdapterError> {
    use std::ffi::c_void;
    use windows::core::{IUnknown, Interface, GUID, HRESULT, HSTRING};
    const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// IUnknown (3) + ten methods before SetDefaultEndpoint(PCWSTR, ERole).
    const SET_DEFAULT_ENDPOINT: usize = 13;
    if !audio_outputs()?.iter().any(|d| d.id == id) {
        return Err(AdapterError::Stale);
    }
    let manual = |e: windows::core::Error| AdapterError::Other(format!("Windows didn't let me switch the output ({}); choose it in Settings › Sound", e.message()));
    let wide = HSTRING::from(id);
    unsafe {
        let unk: IUnknown = CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL).map_err(manual)?;
        let mut raw: *mut c_void = std::ptr::null_mut();
        unk.query(&IID_POLICY_CONFIG, &mut raw).ok().map_err(manual)?;
        // Owns the queried pointer, so it is released at the end.
        let policy = IUnknown::from_raw(raw);
        let vtable = *(policy.as_raw() as *const *const *const c_void);
        let set: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT = std::mem::transmute(*vtable.add(SET_DEFAULT_ENDPOINT));
        // Console, multimedia and communications, like Settings does.
        for role in 0..3 {
            set(policy.as_raw(), PCWSTR(wide.as_ptr()), role).ok().map_err(manual)?;
        }
    }
    std::thread::sleep(Duration::from_millis(250));
    audio_outputs()
}

// ------------------------------------------------------------------ media

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

fn session() -> Result<Option<Session>, AdapterError> {
    com();
    let mgr = Manager::RequestAsync().and_then(|op| op.get()).map_err(|e| err("media sessions", e))?;
    Ok(mgr.GetCurrentSession().ok())
}

fn describe_session(s: &Session) -> MediaState {
    let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
    let app = app.rsplit(['!', '\\']).next().unwrap_or(&app).trim_end_matches(".exe").to_string();
    let (title, artist) = s
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.get())
        .map(|p| (p.Title().map(|t| t.to_string()).unwrap_or_default(), p.Artist().map(|t| t.to_string()).unwrap_or_default()))
        .unwrap_or_default();
    let status = s
        .GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .map(|st| match st {
            Status::Playing => "playing",
            Status::Paused => "paused",
            Status::Stopped => "stopped",
            Status::Changing => "changing",
            Status::Opened => "opened",
            _ => "closed",
        })
        .unwrap_or("unknown")
        .to_string();
    MediaState { app, title, artist, status }
}

pub fn media_state() -> Result<Option<MediaState>, AdapterError> {
    Ok(session()?.map(|s| describe_session(&s)))
}

pub fn media_control(op: MediaOp) -> Result<Option<MediaState>, AdapterError> {
    let Some(s) = session()? else { return Ok(None) };
    let before = describe_session(&s);
    let r = match op {
        MediaOp::Play => s.TryPlayAsync(),
        MediaOp::Pause => s.TryPauseAsync(),
        MediaOp::Toggle => s.TryTogglePlayPauseAsync(),
        MediaOp::Next => s.TrySkipNextAsync(),
        MediaOp::Previous => s.TrySkipPreviousAsync(),
        MediaOp::Stop => s.TryStopAsync(),
    }
    .and_then(|o| o.get())
    .map_err(|e| err("media control", e))?;
    if !r {
        return Err(AdapterError::Other(format!("{} refused the request", if before.app.is_empty() { "the player" } else { &before.app })));
    }
    // The session reports its new state asynchronously; poll briefly.
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(120));
        let now = describe_session(&s);
        let changed = match op {
            MediaOp::Play => now.status == "playing",
            MediaOp::Pause => now.status == "paused",
            MediaOp::Stop => now.status == "stopped" || now.status == "closed",
            MediaOp::Toggle => now.status != before.status,
            MediaOp::Next | MediaOp::Previous => now.title != before.title,
        };
        if changed {
            return Ok(Some(now));
        }
    }
    Ok(Some(describe_session(&s)))
}

// ------------------------------------------------------------------ brightness

fn powershell() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
}

/// Fixed WMI script text; only a validated integer is ever inserted.
fn run_fixed_ps(script: &str) -> Result<String, AdapterError> {
    let mut cmd = std::process::Command::new(powershell());
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| AdapterError::Other(format!("WMI: {e}")))?;
    if !out.status.success() {
        return Err(AdapterError::Other(format!("WMI: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("failed"))));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn brightness() -> Result<u32, AdapterError> {
    let s = run_fixed_ps("(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness")?;
    s.lines()
        .next()
        .and_then(|l| l.trim().parse().ok())
        .ok_or_else(|| AdapterError::Other("this display does not report brightness (external monitors usually don't)".into()))
}

pub fn set_brightness(percent: u32) -> Result<u32, AdapterError> {
    let p = percent.min(100);
    run_fixed_ps(&format!(
        "$m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop | Select-Object -First 1; \
         Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]0; Brightness=[byte]{p}}} | Out-Null"
    ))?;
    std::thread::sleep(Duration::from_millis(250));
    brightness()
}

// ------------------------------------------------------------------ diagnostics

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn system_times() -> Option<(u64, u64)> {
    use windows::Win32::System::Threading::GetSystemTimes;
    let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).ok()? };
    // kernel time includes idle time
    Some((ft(i), ft(k) + ft(u)))
}

struct ProcSample {
    name: String,
    pid: u32,
    cpu_100ns: u64,
    mem: u64,
}

fn processes() -> Vec<ProcSample> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let pid = e.th32ProcessID;
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if pid != 0 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                    let cpu = if GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u).is_ok() { ft(k) + ft(u) } else { 0 };
                    let mut pmc = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                    let mem = if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb).as_bool() { pmc.WorkingSetSize as u64 } else { 0 };
                    let _ = CloseHandle(h);
                    out.push(ProcSample { name, pid, cpu_100ns: cpu, mem });
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub(super) fn gpu() -> Option<GpuUse> {
    let smi = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32\\nvidia-smi.exe"))?;
    if !smi.is_file() {
        return None;
    }
    let mut cmd = std::process::Command::new(smi);
    cmd.args(["--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu", "--format=csv,noheader,nounits"]);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let line = String::from_utf8_lossy(&out.stdout).lines().next()?.to_string();
    let f: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if f.len() < 4 {
        return None;
    }
    Some(GpuUse {
        name: f[0].to_string(),
        utilization: f[1].parse().ok()?,
        memory_used_mb: f[2].parse().ok()?,
        memory_total_mb: f[3].parse().ok()?,
        temperature_c: f.get(4).and_then(|t| t.parse().ok()),
    })
}

pub fn snapshot(sample_ms: u64, cancel: &CancelToken) -> Result<SystemSnapshot, AdapterError> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::{GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};

    let t0 = system_times().ok_or_else(|| AdapterError::Other("CPU counters unavailable".into()))?;
    let p0 = processes();
    let sample = sample_ms.clamp(500, 60_000);
    let mut waited = 0;
    while waited < sample {
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(100));
        waited += 100;
    }
    let t1 = system_times().ok_or_else(|| AdapterError::Other("CPU counters unavailable".into()))?;
    let p1 = processes();
    let total = t1.1.saturating_sub(t0.1).max(1);
    let idle = t1.0.saturating_sub(t0.0);
    let cpu = (100.0 * (total.saturating_sub(idle)) as f64 / total as f64).clamp(0.0, 100.0);

    let mut si = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&mut si) };
    let ncpu = si.dwNumberOfProcessors.max(1);
    // Per app (summed over its processes): share of total CPU capacity.
    let mut by_name: std::collections::HashMap<String, (f64, u64, u32)> = std::collections::HashMap::new();
    for p in &p1 {
        let before = p0.iter().find(|q| q.pid == p.pid && q.name == p.name).map(|q| q.cpu_100ns).unwrap_or(p.cpu_100ns);
        let used = p.cpu_100ns.saturating_sub(before) as f64;
        let share = 100.0 * used / (sample as f64 * 10_000.0 * ncpu as f64);
        let e = by_name.entry(p.name.clone()).or_insert((0.0, 0, p.pid));
        e.0 += share;
        e.1 += p.mem;
    }
    let mut v: Vec<ProcUse> = by_name
        .into_iter()
        .filter(|(n, _)| n != "System Idle Process" && n != "Idle")
        .map(|(name, (cpu, mem, pid))| ProcUse { name, pid, cpu: (cpu * 10.0).round() / 10.0, memory_mb: mem / (1024 * 1024) })
        .collect();
    v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
    let top_cpu: Vec<ProcUse> = v.iter().take(5).cloned().collect();
    v.sort_by(|a, b| b.memory_mb.cmp(&a.memory_mb));
    let top_memory: Vec<ProcUse> = v.iter().take(5).cloned().collect();

    let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut ms).map_err(|e| err("memory", e))? };

    let mut disks = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root: Vec<u16> = format!("{}:\\", (b'A' + i as u8) as char).encode_utf16().chain(Some(0)).collect();
        unsafe {
            if GetDriveTypeW(PCWSTR(root.as_ptr())) != 3 {
                continue; // DRIVE_FIXED only
            }
            let (mut free, mut tot) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut tot), Some(&mut free)).is_ok() {
                disks.push(DiskUse {
                    drive: format!("{}:", (b'A' + i as u8) as char),
                    free_gb: (free as f64 / 1e9 * 10.0).round() / 10.0,
                    total_gb: (tot as f64 / 1e9 * 10.0).round() / 10.0,
                });
            }
        }
    }
    let mut ps = SYSTEM_POWER_STATUS::default();
    let (battery_percent, on_battery) = if unsafe { GetSystemPowerStatus(&mut ps) }.is_ok() && ps.BatteryFlag != 128 && ps.BatteryLifePercent != 255 {
        (Some(ps.BatteryLifePercent as u32), Some(ps.ACLineStatus == 0))
    } else {
        (None, None)
    };
    Ok(SystemSnapshot {
        sample_ms: sample,
        cpu: (cpu * 10.0).round() / 10.0,
        logical_cpus: ncpu,
        memory_used_mb: (ms.ullTotalPhys - ms.ullAvailPhys) / (1024 * 1024),
        memory_total_mb: ms.ullTotalPhys / (1024 * 1024),
        top_cpu,
        top_memory,
        disks,
        gpu: gpu(),
        battery_percent,
        on_battery,
        uptime_h: (unsafe { GetTickCount64() } as f64 / 3.6e6 * 10.0).round() / 10.0,
    })
}

// ------------------------------------------------------------------ Recycle Bin

pub fn recycle(paths: &[PathBuf]) -> Result<(), AdapterError> {
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
    if paths.is_empty() {
        return Ok(());
    }
    // Double-NUL-terminated list of absolute paths.
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        if !p.is_absolute() {
            return Err(AdapterError::Other("relative path refused".into()));
        }
        // The shell refuses the \\?\ form that canonical paths have (found
        // live: error 124), and it can't recycle longer paths at all.
        let plain = crate::files::display(p);
        if plain.encode_utf16().count() >= 260 {
            return Err(AdapterError::Other("that path is too long for the Recycle Bin, so I left the file where it is".into()));
        }
        from.extend(PathBuf::from(plain).as_os_str().encode_wide_compat());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 {
        return Err(AdapterError::Other(format!("the Recycle Bin operation failed (code {r})")));
    }
    if op.fAnyOperationsAborted.as_bool() {
        return Err(AdapterError::Other("the Recycle Bin operation was aborted".into()));
    }
    Ok(())
}

trait EncodeWide {
    fn encode_wide_compat(&self) -> Vec<u16>;
}
impl EncodeWide for std::ffi::OsStr {
    fn encode_wide_compat(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

#[cfg(test)]
mod tests {
    /// The real shell call, on a file of its own, with the canonical path form
    /// the broker passes.
    #[test]
    fn a_canonical_path_goes_to_the_recycle_bin() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("zeno recycle test.txt");
        std::fs::write(&f, "x").unwrap();
        let c = std::fs::canonicalize(&f).unwrap();
        assert!(c.to_string_lossy().starts_with(r"\\?\"));
        super::recycle(&[c]).unwrap();
        assert!(!f.exists());
    }
}
