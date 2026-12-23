//! Windows device, network, power-plan and session adapters (read first;
//! changes only through documented APIs, never registry edits).
//!
//! * Wi-Fi: Native Wifi API (WlanEnumInterfaces / WlanQueryInterface).
//! * Bluetooth: Windows.Devices.Radios (radio state) and
//!   Windows.Devices.Enumeration (connected devices).
//! * Connectivity: Network List Manager (INetworkListManager::GetConnectivity).
//! * Power plans: PowerEnumerate / PowerReadFriendlyName / PowerGetActiveScheme
//!   / PowerSetActiveScheme (the documented power-scheme API).
//! * Session: LockWorkStation, SetSuspendState, and the fixed system
//!   `shutdown.exe` with a delay (never /f: apps are never force-closed).

use super::desktop::{DeviceStatus, PowerPlan, SessionOp, WifiState};
use super::AdapterError;
use windows::core::GUID;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, WIN32_ERROR};

// ------------------------------------------------------------------ Wi-Fi

pub fn wifi() -> Option<WifiState> {
    use windows::Win32::NetworkManagement::WiFi::*;
    unsafe {
        let mut ver = 0u32;
        let mut h = HANDLE::default();
        if WlanOpenHandle(2, None, &mut ver, &mut h) != ERROR_SUCCESS.0 {
            return None; // WLAN service not running / no Wi-Fi hardware
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut out: Option<WifiState> = None;
        if WlanEnumInterfaces(h, None, &mut list) == ERROR_SUCCESS.0 && !list.is_null() {
            let n = (*list).dwNumberOfItems as usize;
            let first = (*list).InterfaceInfo.as_ptr();
            for i in 0..n {
                let info = &*first.add(i);
                let mut st = WifiState { adapter: String::from_utf16_lossy(&info.strInterfaceDescription).trim_end_matches('\0').to_string(), connected: info.isState == wlan_interface_state_connected, ssid: None, signal: None, radio_on: None };
                // Radio state (software and hardware switches).
                let mut size = 0u32;
                let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
                if WlanQueryInterface(h, &info.InterfaceGuid, wlan_intf_opcode_radio_state, None, &mut size, &mut data, None) == ERROR_SUCCESS.0 && !data.is_null() {
                    let rs = &*(data as *const WLAN_RADIO_STATE);
                    if rs.dwNumberOfPhys > 0 {
                        let p = rs.PhyRadioState[0];
                        st.radio_on = Some(p.dot11SoftwareRadioState == dot11_radio_state_on && p.dot11HardwareRadioState == dot11_radio_state_on);
                    }
                    WlanFreeMemory(data);
                }
                if st.connected {
                    let mut size = 0u32;
                    let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
                    if WlanQueryInterface(h, &info.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) == ERROR_SUCCESS.0 && !data.is_null() {
                        let c = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                        let s = &c.wlanAssociationAttributes.dot11Ssid;
                        let len = (s.uSSIDLength as usize).min(32);
                        st.ssid = Some(String::from_utf8_lossy(&s.ucSSID[..len]).to_string());
                        st.signal = Some(c.wlanAssociationAttributes.wlanSignalQuality.min(100));
                        WlanFreeMemory(data);
                    }
                }
                // Prefer the connected interface if there are several.
                if out.as_ref().map(|o| !o.connected && st.connected).unwrap_or(true) {
                    out = Some(st);
                }
            }
            WlanFreeMemory(list as *const _);
        }
        WlanCloseHandle(h, None);
        out
    }
}

// ------------------------------------------------------------------ Bluetooth

/// Bluetooth radio on/off (None = no Bluetooth radio reported).
pub fn bluetooth_radio() -> Option<bool> {
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    let radios = Radio::GetRadiosAsync().ok()?.get().ok()?;
    let mut found = None;
    for r in radios {
        if r.Kind().ok() == Some(RadioKind::Bluetooth) {
            let on = r.State().ok() == Some(RadioState::On);
            found = Some(found.unwrap_or(false) || on);
        }
    }
    found
}

/// Names of currently connected Bluetooth devices (classic and LE).
pub fn bluetooth_connected() -> Vec<String> {
    use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
    use windows::Devices::Enumeration::DeviceInformation;
    let mut names: Vec<String> = Vec::new();
    let sels = [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok(),
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok(),
    ];
    for sel in sels.into_iter().flatten() {
        if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) {
            if let Ok(col) = op.get() {
                for d in col {
                    if let Ok(n) = d.Name() {
                        let n = n.to_string();
                        if !n.trim().is_empty() && !names.contains(&n) {
                            names.push(n);
                        }
                    }
                }
            }
        }
    }
    names
}

// ------------------------------------------------------------------ connectivity

/// Some(true) = internet reachable, Some(false) = no connectivity at all,
/// None = Network List Manager unavailable. "local" means a network without
/// internet.
pub fn connectivity() -> Option<(bool, bool)> {
    use windows::Win32::Networking::NetworkListManager::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let nlm: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let c = nlm.GetConnectivity().ok()?.0;
        let internet = c & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0;
        let any = c != NLM_CONNECTIVITY_DISCONNECTED.0;
        Some((any, internet))
    }
}

// ------------------------------------------------------------------ battery

/// (percent, on battery, charging) from GetSystemPowerStatus.
pub fn battery() -> (Option<u32>, Option<bool>, Option<bool>) {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut ps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut ps) }.is_err() || ps.BatteryFlag == 128 {
        return (None, None, None); // no system battery
    }
    let pct = (ps.BatteryLifePercent != 255).then_some(ps.BatteryLifePercent as u32);
    let on_batt = match ps.ACLineStatus {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    };
    let charging = (ps.BatteryFlag != 255).then_some(ps.BatteryFlag & 8 != 0);
    (pct, on_batt, charging)
}

// ------------------------------------------------------------------ power plans

fn guid_str(g: &GUID) -> String {
    format!("{g:?}").to_lowercase()
}

fn friendly_name(g: &GUID) -> String {
    use windows::Win32::System::Power::PowerReadFriendlyName;
    unsafe {
        let mut size = 0u32;
        let _ = PowerReadFriendlyName(None, Some(g), None, None, None, &mut size);
        if size == 0 || size > 4096 {
            return String::new();
        }
        let mut buf = vec![0u8; size as usize];
        if PowerReadFriendlyName(None, Some(g), None, None, Some(buf.as_mut_ptr()), &mut size) != WIN32_ERROR(0) {
            return String::new();
        }
        let wide: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string()
    }
}

fn active_scheme() -> Option<GUID> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::System::Power::PowerGetActiveScheme;
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p) != WIN32_ERROR(0) || p.is_null() {
            return None;
        }
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as *mut _)));
        Some(g)
    }
}

pub fn power_plans() -> Result<Vec<PowerPlan>, AdapterError> {
    use windows::Win32::System::Power::{PowerEnumerate, ACCESS_SCHEME};
    let active = active_scheme();
    let mut out = Vec::new();
    unsafe {
        for i in 0..32u32 {
            let mut g = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let r = PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut GUID as *mut u8), &mut size);
            if r != WIN32_ERROR(0) {
                break;
            }
            out.push(PowerPlan { guid: guid_str(&g), name: friendly_name(&g), active: Some(g) == active });
        }
    }
    // Modern-standby laptops list only the active and Balanced plans, but the
    // built-in ones stay installed and can be activated (found live: after
    // leaving High performance it vanished from the list, so it couldn't be
    // put back). A plan that has a name is there.
    const BUILT_IN: [u128; 3] = [0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c, 0xa1841308_3541_4fab_bc81_f71556f20b4a, 0x381b4222_f694_41f0_9685_ff5bb260df2e];
    for g in BUILT_IN.map(GUID::from_u128) {
        let id = guid_str(&g);
        if !out.iter().any(|p| p.guid == id) {
            let name = friendly_name(&g);
            if !name.is_empty() {
                out.push(PowerPlan { guid: id, name, active: Some(g) == active });
            }
        }
    }
    if out.is_empty() {
        return Err(AdapterError::Other("Windows didn't list any power plans (modern standby PCs may expose only power modes in Settings)".into()));
    }
    Ok(out)
}

pub fn set_power_plan(guid: &str) -> Result<Vec<PowerPlan>, AdapterError> {
    use windows::Win32::System::Power::PowerSetActiveScheme;
    let plans = power_plans()?;
    // Only a plan that is installed can be activated.
    let target = plans.iter().find(|p| p.guid == guid).ok_or_else(|| AdapterError::Other("that power plan isn't installed".into()))?;
    let g = GUID::try_from(target.guid.trim_matches(|c| c == '{' || c == '}')).map_err(|_| AdapterError::Other("invalid plan id".into()))?;
    let r = unsafe { PowerSetActiveScheme(None, Some(&g)) };
    if r != WIN32_ERROR(0) {
        return Err(AdapterError::Other(format!("Windows refused the power plan change (error {})", r.0)));
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
    power_plans()
}

// ------------------------------------------------------------------ session

fn shutdown_exe() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    root.join("System32").join("shutdown.exe")
}

/// Run the fixed system shutdown.exe with validated arguments only.
fn shutdown(args: &[&str]) -> Result<i32, AdapterError> {
    use std::os::windows::process::CommandExt;
    let st = std::process::Command::new(shutdown_exe())
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| AdapterError::Other(format!("could not run shutdown.exe: {e}")))?;
    Ok(st.code().unwrap_or(-1))
}

pub fn session(op: SessionOp) -> Result<String, AdapterError> {
    match op {
        SessionOp::Lock => unsafe {
            windows::Win32::System::Shutdown::LockWorkStation().map_err(|e| AdapterError::Other(format!("Windows refused to lock: {e}")))?;
            Ok("Windows accepted the lock request.".into())
        },
        SessionOp::Sleep => {
            // bForce is ignored on modern Windows; apps are notified normally.
            let ok = unsafe { windows::Win32::System::Power::SetSuspendState(false, false, false) };
            if ok {
                Ok("The PC went to sleep and has woken up again.".into())
            } else {
                Err(AdapterError::Other("Windows refused the sleep request (sleep may be disabled by policy or hardware)".into()))
            }
        }
        SessionOp::Shutdown { delay_s } | SessionOp::Restart { delay_s } => {
            let flag = if matches!(op, SessionOp::Shutdown { .. }) { "/s" } else { "/r" };
            let d = delay_s.clamp(30, 24 * 3600).to_string();
            match shutdown(&[flag, "/t", &d])? {
                0 => Ok(format!("Windows scheduled it in {d} s and shows its own notice; open apps are asked to close normally.")),
                1190 => Err(AdapterError::Other("a shutdown is already scheduled; cancel it first".into())),
                c => Err(AdapterError::Other(format!("shutdown.exe returned {c}"))),
            }
        }
        SessionOp::CancelShutdown => match shutdown(&["/a"])? {
            0 => Ok("cancelled".into()),
            1116 => Err(AdapterError::Other("no shutdown or restart was scheduled".into())),
            c => Err(AdapterError::Other(format!("shutdown.exe returned {c}"))),
        },
    }
}

/// Everything at once for "device status".
pub fn status() -> DeviceStatus {
    let (battery_percent, on_battery, charging) = battery();
    let conn = connectivity();
    DeviceStatus {
        wifi: wifi(),
        bluetooth_on: bluetooth_radio(),
        bluetooth_connected: bluetooth_connected(),
        network_connected: conn.map(|c| c.0),
        internet: conn.map(|c| c.1),
        power_plan: power_plans().ok().and_then(|ps| ps.into_iter().find(|p| p.active).map(|p| p.name)),
        battery_percent,
        on_battery,
        charging,
    }
}
