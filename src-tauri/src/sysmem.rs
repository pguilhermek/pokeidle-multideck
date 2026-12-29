use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SystemStats {
    pub ram_free_gb: f64,
    pub ram_total_gb: f64,
    pub app_ram_mb: f64,
}

#[cfg(windows)]
pub fn read_system_stats() -> SystemStats {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let (ram_free_gb, ram_total_gb) = unsafe {
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            (
                mem.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0),
                mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0),
            )
        } else {
            (0.0, 0.0)
        }
    };

    let mut pmc = PROCESS_MEMORY_COUNTERS::default();
    let app_ram_mb = unsafe {
        let proc = GetCurrentProcess();
        if GetProcessMemoryInfo(
            proc,
            &mut pmc,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .is_ok()
        {
            pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    };

    SystemStats {
        ram_free_gb,
        ram_total_gb,
        app_ram_mb,
    }
}

#[cfg(not(windows))]
pub fn read_system_stats() -> SystemStats {
    SystemStats {
        ram_free_gb: 0.0,
        ram_total_gb: 0.0,
        app_ram_mb: 0.0,
    }
}
