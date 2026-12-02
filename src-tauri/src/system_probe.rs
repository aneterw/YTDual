use std::process::Command;
use std::sync::OnceLock;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

use crate::config_store::PerformanceMode;

#[derive(Debug, Clone, serde::Serialize)]
pub struct SystemInfo {
    pub cpu_name: String,
    pub cpu_cores: u32,
    pub gpu_names: Vec<String>,
    pub recommended: PerformanceMode,
}

static CACHE: OnceLock<SystemInfo> = OnceLock::new();

fn ps(command: &str) -> String {
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", command]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_string(),
        Err(_) => String::new(),
    }
}

fn detect_raw() -> SystemInfo {
    let cpu_name = ps("(Get-CimInstance Win32_Processor | Select-Object -First 1).Name");
    let cpu_cores = ps("(Get-CimInstance Win32_Processor | Select-Object -First 1).NumberOfCores")
        .parse::<u32>()
        .unwrap_or(0);
    let gpu_raw = ps("(Get-CimInstance Win32_VideoController).Name -join ';'");
    let gpu_names: Vec<String> = gpu_raw
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let recommended = classify(&gpu_names, cpu_cores);
    SystemInfo { cpu_name, cpu_cores, gpu_names, recommended }
}

fn classify(gpu_names: &[String], cpu_cores: u32) -> PerformanceMode {
    let joined = gpu_names.join(" ").to_lowercase();

    let software = [
        "basic display", "warp", "software", "llvmpipe", "vmware",
        "virtualbox", "hyper-v", "remote display",
    ];
    if joined.is_empty() || software.iter().any(|k| joined.contains(k)) || cpu_cores <= 2 {
        return PerformanceMode::Low;
    }

    let discrete = ["nvidia", "geforce", "rtx", "gtx", "radeon rx", "arc"];
    if discrete.iter().any(|k| joined.contains(k)) && cpu_cores >= 4 {
        return PerformanceMode::High;
    }

    PerformanceMode::Medium
}

pub fn detect() -> &'static SystemInfo {
    CACHE.get_or_init(detect_raw)
}

#[tauri::command]
pub fn get_system_info() -> SystemInfo {
    detect().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_software_adapter_as_low() {
        let gpus = vec!["Microsoft Basic Display Adapter".to_string()];
        assert_eq!(classify(&gpus, 8), PerformanceMode::Low);
    }

    #[test]
    fn classifies_discrete_gpu_as_high() {
        let gpus = vec!["NVIDIA GeForce RTX 4070".to_string()];
        assert_eq!(classify(&gpus, 8), PerformanceMode::High);
    }

    #[test]
    fn classifies_integrated_gpu_as_medium() {
        let gpus = vec!["Intel(R) UHD Graphics 770".to_string()];
        assert_eq!(classify(&gpus, 8), PerformanceMode::Medium);
    }

    #[test]
    fn classifies_low_core_count_as_low() {
        let gpus = vec!["Intel(R) Iris(R) Xe Graphics".to_string()];
        assert_eq!(classify(&gpus, 2), PerformanceMode::Low);
    }
}
