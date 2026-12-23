//! This PC's hardware and what ZENO should use on it (SOP Phase 5:
//! "work on different supported Windows computers"). Detection reads the
//! WMI classes, whose names are the same in every Windows language; the
//! recommendation is pure and tested.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vendor: String,
    /// Dedicated video memory, GB (None = not reported reliably).
    pub vram_gb: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Hardware {
    pub cpu: String,
    pub cores: u32,
    pub threads: u32,
    pub ram_gb: f64,
    pub gpus: Vec<Gpu>,
    pub os: String,
    pub build: u32,
    pub arch: String,
    pub battery: bool,
    pub free_disk_gb: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Recommendation {
    /// faster-whisper size: "small" | "base" | "tiny".
    pub speech_model: String,
    /// "cuda" when an NVIDIA GPU can run it, else "cpu".
    pub speech_device: String,
    /// Install the CUDA libraries (~1.1 GB) for speech.
    pub gpu_libraries: bool,
    /// An Ollama model that fits this PC, or None (too little memory).
    pub conversation_model: Option<String>,
    pub notes: Vec<String>,
    pub supported: bool,
}

pub fn nvidia(h: &Hardware) -> Option<&Gpu> {
    h.gpus.iter().find(|g| g.vendor.to_lowercase().contains("nvidia") || g.name.to_lowercase().contains("nvidia"))
}

/// What to install and use. `tamil` = the user speaks Tamil/Tanglish
/// (prefer a multilingual model).
pub fn recommend(h: &Hardware, tamil: bool) -> Recommendation {
    let mut r = Recommendation { supported: true, ..Default::default() };
    if h.build > 0 && h.build < 19041 {
        r.supported = false;
        r.notes.push("Windows 10 version 2004 (build 19041) or newer is required.".into());
    }
    if h.arch.to_lowercase().contains("arm") {
        r.notes.push("On ARM PCs the speech engine runs in emulation and is slower.".into());
    }
    let nv = nvidia(h);
    let vram = nv.and_then(|g| g.vram_gb).unwrap_or(0.0);
    // Speech: CUDA on NVIDIA GPUs with >= 2 GB; CPU otherwise.
    if nv.is_some() && vram >= 2.0 {
        r.speech_device = "cuda".into();
        r.gpu_libraries = true;
        r.speech_model = "small".into();
    } else {
        r.speech_device = "cpu".into();
        r.speech_model = if h.ram_gb >= 7.5 && h.threads >= 8 { "small" } else if h.ram_gb >= 3.5 { "base" } else { "tiny" }.into();
        if nv.is_some() {
            r.notes.push("The NVIDIA GPU has too little memory for speech; the CPU is used.".into());
        }
    }
    if r.speech_model != "small" {
        r.notes.push(format!("The \"{}\" speech model is used: faster on this PC, a little less accurate (Tamil especially).", r.speech_model));
    }
    // Conversation model: what fits in RAM (or VRAM) after Windows and ZENO.
    // A 4 GB card holds a 4-billion-parameter model beside speech, tightly.
    let card = if vram >= 6.0 { vram } else if vram >= 3.9 && h.ram_gb >= 5.0 { 3.0 } else { 0.0 };
    let budget = (h.ram_gb - 4.0).max(0.0).max(card);
    // Tamil: Gemma 3 is the smallest family that passed ZENO's own Tamil
    // conversations; Qwen 2.5 and Llama 3 don't know the language.
    r.conversation_model = match (budget, tamil) {
        (b, true) if b >= 3.0 => Some(crate::local_model::TAMIL_MODEL.into()),
        (b, false) if b >= 9.0 => Some("llama3.1:8b".into()),
        (b, false) if b >= 3.0 => Some("qwen2.5:3b".into()),
        (b, _) if b >= 1.5 => Some("qwen2.5:1.5b".into()),
        _ => None,
    };
    if r.conversation_model.is_some() && h.ram_gb < 7.0 {
        r.notes.push("Memory is tight on this PC: close big apps before a longer conversation. ZENO doesn't load the model when there is too little room.".into());
    }
    if tamil && r.conversation_model.as_deref().is_some_and(|m| !crate::dialogue::knows_tamil("ollama", m)) {
        r.notes.push("This PC has room only for a conversation model that speaks English; ZENO's own commands and replies still work in Tamil.".into());
    }
    if r.conversation_model.is_none() {
        r.notes.push("Too little memory for a local conversation model; ZENO's commands still work offline (or choose a cloud model).".into());
    }
    if h.free_disk_gb > 0.0 && h.free_disk_gb < 6.0 {
        r.notes.push(format!("Only {:.0} GB free: the speech engine and models need about 3–6 GB.", h.free_disk_gb));
    }
    r
}

/// Read this PC's hardware (WMI, one PowerShell call, ~1 s).
#[cfg(windows)]
pub fn detect() -> Hardware {
    use std::os::windows::process::CommandExt;
    let script = "$c=Get-CimInstance Win32_Processor | Select-Object -First 1 Name,NumberOfCores,NumberOfLogicalProcessors; \
        $cs=Get-CimInstance Win32_ComputerSystem | Select-Object TotalPhysicalMemory; \
        $os=Get-CimInstance Win32_OperatingSystem | Select-Object Caption,BuildNumber,OSArchitecture; \
        $g=@(Get-CimInstance Win32_VideoController | Select-Object Name,AdapterCompatibility,AdapterRAM); \
        $b=@(Get-CimInstance Win32_Battery).Count; \
        $d=Get-CimInstance Win32_LogicalDisk -Filter \"DeviceID='$($env:SystemDrive)'\" | Select-Object FreeSpace; \
        [pscustomobject]@{cpu=$c;cs=$cs;os=$os;gpu=$g;battery=$b;disk=$d} | ConvertTo-Json -Depth 4 -Compress";
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let ps = std::path::PathBuf::from(root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let out = std::process::Command::new(ps).args(["-NoProfile", "-NonInteractive", "-Command", script]).stdin(std::process::Stdio::null()).creation_flags(0x0800_0000).output();
    let Ok(out) = out else { return Hardware::default() };
    let v: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim().trim_start_matches('\u{feff}')).unwrap_or_default();
    let mut h = Hardware {
        cpu: v["cpu"]["Name"].as_str().unwrap_or("").trim().to_string(),
        cores: v["cpu"]["NumberOfCores"].as_u64().unwrap_or(0) as u32,
        threads: v["cpu"]["NumberOfLogicalProcessors"].as_u64().unwrap_or(0) as u32,
        ram_gb: v["cs"]["TotalPhysicalMemory"].as_f64().unwrap_or(0.0) / 1_073_741_824.0,
        os: v["os"]["Caption"].as_str().unwrap_or("").to_string(),
        build: v["os"]["BuildNumber"].as_str().and_then(|b| b.parse().ok()).unwrap_or(0),
        arch: v["os"]["OSArchitecture"].as_str().unwrap_or("").to_string(),
        battery: v["battery"].as_u64().unwrap_or(0) > 0,
        free_disk_gb: v["disk"]["FreeSpace"].as_f64().unwrap_or(0.0) / 1_073_741_824.0,
        gpus: vec![],
    };
    for g in v["gpu"].as_array().cloned().unwrap_or_default() {
        let name = g["Name"].as_str().unwrap_or("").to_string();
        if name.is_empty() || name.to_lowercase().contains("basic display") || name.to_lowercase().contains("remote") {
            continue;
        }
        // AdapterRAM is a 32-bit value (wrong above 4 GB): prefer nvidia-smi.
        let wmi = g["AdapterRAM"].as_f64().map(|b| b / 1_073_741_824.0).filter(|x| *x > 0.1);
        h.gpus.push(Gpu { vendor: g["AdapterCompatibility"].as_str().unwrap_or("").to_string(), vram_gb: wmi, name });
    }
    if let Some(mb) = nvidia_smi_vram_mb() {
        if let Some(g) = h.gpus.iter_mut().find(|g| g.name.to_lowercase().contains("nvidia")) {
            g.vram_gb = Some(mb as f64 / 1024.0);
        }
    }
    h
}

#[cfg(windows)]
fn nvidia_smi_vram_mb() -> Option<u64> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let smi = [std::path::PathBuf::from(&root).join("System32\\nvidia-smi.exe"), std::path::PathBuf::from("C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvidia-smi.exe")].into_iter().find(|p| p.is_file())?;
    let out = std::process::Command::new(smi).args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"]).stdin(std::process::Stdio::null()).creation_flags(0x0800_0000).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().next()?.trim().parse().ok()
}

#[cfg(not(windows))]
pub fn detect() -> Hardware {
    Hardware::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(ram: f64, threads: u32, gpu: Option<(&str, f64)>) -> Hardware {
        Hardware {
            cpu: "x".into(),
            cores: threads / 2,
            threads,
            ram_gb: ram,
            gpus: gpu.map(|(n, v)| vec![Gpu { name: n.into(), vendor: if n.contains("NVIDIA") { "NVIDIA".into() } else { "Intel Corporation".into() }, vram_gb: Some(v) }]).unwrap_or_default(),
            os: "Windows 11".into(),
            build: 22631,
            arch: "64-bit".into(),
            battery: true,
            free_disk_gb: 50.0,
        }
    }

    #[test]
    fn this_pc_class_gets_cuda_small_and_a_small_model() {
        // i5-12500H, 7.7 GB, RTX 3050 4 GB (the development laptop).
        let r = recommend(&pc(7.7, 16, Some(("NVIDIA GeForce RTX 3050 Laptop GPU", 4.0))), true);
        assert_eq!((r.speech_device.as_str(), r.speech_model.as_str(), r.gpu_libraries), ("cuda", "small", true));
        assert_eq!(r.conversation_model.as_deref(), Some(crate::local_model::TAMIL_MODEL), "knows Tamil, fits 7.7 GB");
        assert!(r.supported);
    }

    #[test]
    fn a_small_pc_with_a_4_gb_card_can_talk_but_is_warned() {
        let r = recommend(&pc(5.45, 16, Some(("NVIDIA GeForce RTX 3050 Laptop GPU", 4.0))), true);
        assert_eq!(r.conversation_model.as_deref(), Some(crate::local_model::TAMIL_MODEL));
        assert!(r.notes.iter().any(|n| n.contains("Memory is tight")), "{:?}", r.notes);
        assert!(recommend(&pc(5.45, 8, None), true).conversation_model.is_none(), "without a card there is no room");
    }

    #[test]
    fn low_and_high_end_pcs() {
        let r = recommend(&pc(4.0, 4, Some(("Intel UHD Graphics", 1.0))), false);
        assert_eq!((r.speech_device.as_str(), r.speech_model.as_str()), ("cpu", "base"));
        assert!(r.conversation_model.is_none());
        let r = recommend(&pc(32.0, 24, Some(("NVIDIA GeForce RTX 4070", 12.0))), false);
        assert_eq!(r.conversation_model.as_deref(), Some("llama3.1:8b"));
        let r = recommend(&pc(16.0, 8, None), true);
        assert_eq!((r.speech_device.as_str(), r.conversation_model.as_deref()), ("cpu", Some(crate::local_model::TAMIL_MODEL)));
        let old = Hardware { build: 18363, ..pc(8.0, 8, None) };
        assert!(!recommend(&old, false).supported);
    }
}
