//! More diagnostics: network test (DNS + connection timing), network and
//! disk activity, startup items, temporary files and windowed processes.
//! Activity uses the WMI performance classes, whose names are the same on
//! every Windows language (counter paths are localized and would break).

use super::desktop::{BatteryHealth, DiskActivity, NetActivity, NetTest, StartupItem, TempFiles};
use super::AdapterError;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

fn run_ps(script: &str) -> Result<String, AdapterError> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let ps = PathBuf::from(root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let out = std::process::Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| AdapterError::Other(format!("WMI: {e}")))?;
    if !out.status.success() {
        return Err(AdapterError::Other(format!("WMI: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("failed"))));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn json_rows(s: &str) -> Vec<serde_json::Value> {
    match serde_json::from_str::<serde_json::Value>(s.trim_start_matches('\u{feff}')) {
        Ok(serde_json::Value::Array(a)) => a,
        Ok(o @ serde_json::Value::Object(_)) => vec![o],
        _ => vec![],
    }
}

/// Resolve and connect with a deadline (no external tools).
fn timed<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<(T, u128)> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let r = f();
        let _ = tx.send(r.map(|v| (v, t0.elapsed().as_millis())));
    });
    rx.recv_timeout(limit).ok().flatten()
}

pub fn network_test() -> NetTest {
    let dns = timed(Duration::from_secs(4), || "www.msftconnecttest.com:80".to_socket_addrs().ok().and_then(|mut a| a.next()));
    let mut connect = Vec::new();
    for (label, addr) in [("Cloudflare (1.1.1.1)", "1.1.1.1:443"), ("Google DNS (8.8.8.8)", "8.8.8.8:443")] {
        let a = addr.parse().unwrap();
        let r = timed(Duration::from_secs(4), move || TcpStream::connect_timeout(&a, Duration::from_secs(3)).ok().map(|_| ()));
        connect.push((label.to_string(), r.map(|(_, ms)| ms as u64)));
    }
    let web = dns.as_ref().and_then(|(addr, _)| {
        let a = *addr;
        timed(Duration::from_secs(4), move || TcpStream::connect_timeout(&a, Duration::from_secs(3)).ok().map(|_| ())).map(|(_, ms)| ms as u64)
    });
    NetTest { dns_ms: dns.as_ref().map(|(_, ms)| *ms as u64), web_ms: web, connect }
}

pub fn network_activity() -> Result<NetActivity, AdapterError> {
    // Formatted perf data: the first query primes it; the second is the rate.
    let script = "$q='SELECT Name,BytesReceivedPersec,BytesSentPersec FROM Win32_PerfFormattedData_Tcpip_NetworkInterface'; $null=Get-CimInstance -Query $q; Start-Sleep -Milliseconds 1000; Get-CimInstance -Query $q | Select-Object Name,BytesReceivedPersec,BytesSentPersec | ConvertTo-Json -Compress";
    let rows = json_rows(&run_ps(script)?);
    let mut a = NetActivity::default();
    for r in rows {
        let rx = r["BytesReceivedPersec"].as_u64().unwrap_or(0);
        let tx = r["BytesSentPersec"].as_u64().unwrap_or(0);
        a.rx_bps += rx;
        a.tx_bps += tx;
        if rx + tx > 0 {
            a.busiest.push((r["Name"].as_str().unwrap_or("").to_string(), rx + tx));
        }
    }
    a.busiest.sort_by(|x, y| y.1.cmp(&x.1));
    a.busiest.truncate(3);
    Ok(a)
}

pub fn disk_activity() -> Result<DiskActivity, AdapterError> {
    let script = "$q=\"SELECT DiskReadBytesPersec,DiskWriteBytesPersec,PercentDiskTime FROM Win32_PerfFormattedData_PerfDisk_PhysicalDisk WHERE Name='_Total'\"; $null=Get-CimInstance -Query $q; Start-Sleep -Milliseconds 1000; Get-CimInstance -Query $q | Select-Object DiskReadBytesPersec,DiskWriteBytesPersec,PercentDiskTime | ConvertTo-Json -Compress";
    let r = json_rows(&run_ps(script)?).into_iter().next().ok_or_else(|| AdapterError::Other("no disk counters".into()))?;
    Ok(DiskActivity {
        read_bps: r["DiskReadBytesPersec"].as_u64().unwrap_or(0),
        write_bps: r["DiskWriteBytesPersec"].as_u64().unwrap_or(0),
        busy_percent: r["PercentDiskTime"].as_u64().unwrap_or(0).min(100) as u32,
    })
}

pub fn startup_items() -> Result<Vec<StartupItem>, AdapterError> {
    let rows = json_rows(&run_ps("Get-CimInstance Win32_StartupCommand | Select-Object Name,Command,Location,User | ConvertTo-Json -Compress")?);
    Ok(rows
        .into_iter()
        .map(|r| StartupItem {
            name: r["Name"].as_str().unwrap_or("").to_string(),
            command: r["Command"].as_str().unwrap_or("").chars().take(200).collect(),
            location: r["Location"].as_str().unwrap_or("").to_string(),
        })
        .filter(|s| !s.name.is_empty())
        .collect())
}

/// Battery wear from Windows' own battery report (no administrator rights).
pub fn battery_health() -> Result<BatteryHealth, AdapterError> {
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.map_err(|e| AdapterError::Other(e.message()))?;
    let mut b = BatteryHealth {
        percent: (p.BatteryLifePercent <= 100 && p.BatteryFlag & 128 == 0).then_some(p.BatteryLifePercent as u32),
        plugged_in: match p.ACLineStatus {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        minutes_left: (p.BatteryLifeTime != u32::MAX).then_some(p.BatteryLifeTime / 60),
        ..Default::default()
    };
    if b.percent.is_none() {
        return Ok(b);
    }
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let out = std::env::temp_dir().join(format!("{}.xml", crate::ids::new_id("zeno-battery")));
    let run = std::process::Command::new(PathBuf::from(root).join("System32\\powercfg.exe")).args(["/batteryreport", "/xml", "/output"]).arg(&out).stdin(std::process::Stdio::null()).creation_flags(0x0800_0000).output();
    let xml = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    if run.is_ok_and(|o| o.status.success()) {
        // Inside <Batteries>: the history further down repeats the names.
        let part = xml.split("<Batteries>").nth(1).and_then(|x| x.split("</Batteries>").next()).unwrap_or("").to_string();
        let num = |t: &str| part.split(&format!("<{t}>")).nth(1).and_then(|x| x.split('<').next()).and_then(|x| x.trim().parse::<u64>().ok());
        b.design_mwh = num("DesignCapacity");
        b.full_mwh = num("FullChargeCapacity");
        b.cycles = num("CycleCount").map(|c| c as u32);
    }
    Ok(b)
}

/// Thermal zones Windows can read, and the graphics card's own sensor.
pub fn temperatures() -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = run_ps("Get-CimInstance Win32_PerfFormattedData_Counters_ThermalZoneInformation -ErrorAction SilentlyContinue | Select-Object Name,HighPrecisionTemperature | ConvertTo-Json -Compress")
        .map(|s| json_rows(&s))
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            let c = r["HighPrecisionTemperature"].as_f64()? / 10.0 - 273.15;
            // Boards without a sensor report 0 K or a fixed 27 °C-like stub.
            (10.0..=115.0).contains(&c).then(|| (format!("Thermal zone {}", r["Name"].as_str().unwrap_or("").rsplit(['\\', '.']).next().unwrap_or("")), c))
        })
        .collect();
    if let Some((n, t)) = super::win_system::gpu().and_then(|g| g.temperature_c.map(|t| (g.name, t))) {
        v.push((format!("Graphics card ({n})"), t as f64));
    }
    v
}

/// Files in the user's TEMP folder older than `min_age_days` (bounded walk).
pub fn temp_files(min_age_days: u64) -> TempFiles {
    let root = std::env::var_os("TEMP").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let cutoff = SystemTime::now() - Duration::from_secs(min_age_days * 86_400);
    let mut out = TempFiles { folder: root.to_string_lossy().to_string(), ..Default::default() };
    let mut stack = vec![(root, 0usize)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 50_000 {
                out.partial = true;
                return out;
            }
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                if depth < 6 {
                    stack.push((e.path(), depth + 1));
                }
                continue;
            }
            if m.modified().map(|t| t < cutoff).unwrap_or(false) {
                out.count += 1;
                out.bytes += m.len();
                if out.paths.len() < 5000 {
                    out.paths.push(e.path());
                }
            }
        }
    }
    out
}
