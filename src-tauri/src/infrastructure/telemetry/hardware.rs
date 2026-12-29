use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::Utc;
use sysinfo::{Components, Disks, Pid, ProcessesToUpdate, System};

use crate::domain::telemetry::HostTelemetry;

const DISK_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const THERMAL_REFRESH_INTERVAL: Duration = Duration::from_secs(10);

/// Real-time host hardware telemetry collector (CPU, RAM, Disk, Thermal Sensors).
pub struct HardwareMonitor {
    system: Mutex<System>,
    disks: Mutex<(Disks, Instant)>,
    components: Mutex<(Components, Instant)>,
}

impl Default for HardwareMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl HardwareMonitor {
    pub fn new() -> Self {
        let mut system = System::new_all();
        system.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let components = Components::new_with_refreshed_list();
        let now = Instant::now();
        Self {
            system: Mutex::new(system),
            disks: Mutex::new((disks, now)),
            components: Mutex::new((components, now)),
        }
    }

    /// Collects host CPU%, RAM, available disk space for `data_path`, and CPU thermal reading.
    pub fn sample(
        &self,
        data_path: &Path,
        thermal_threshold_c: f32,
        anti_sleep_active: bool,
    ) -> HostTelemetry {
        let (cpu_usage_pct, cpu_cores, ram_used_mb, ram_total_mb) =
            if let Ok(mut sys) = self.system.lock() {
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                let usage = sys.global_cpu_usage();
                let cores = sys.cpus().len().max(1);
                let used = sys.used_memory() / (1024 * 1024);
                let total = sys.total_memory() / (1024 * 1024);
                (usage, cores, used, total)
            } else {
                (0.0, 1, 0, 0)
            };

        let (disk_free_gb, disk_total_gb) = if let Ok(mut guard) = self.disks.lock() {
            let (ref mut disks, ref mut last_refresh) = *guard;
            if last_refresh.elapsed() >= DISK_REFRESH_INTERVAL {
                disks.refresh(true);
                *last_refresh = Instant::now();
            }
            let best_disk = disks
                .iter()
                .filter(|d| data_path.starts_with(d.mount_point()))
                .max_by_key(|d| d.mount_point().as_os_str().len())
                .or_else(|| disks.iter().next());

            if let Some(d) = best_disk {
                let free = d.available_space() as f64 / 1_073_741_824.0;
                let total = d.total_space() as f64 / 1_073_741_824.0;
                (free, total)
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        let cpu_temp_celsius = if let Ok(mut guard) = self.components.lock() {
            let (ref mut comps, ref mut last_refresh) = *guard;
            if last_refresh.elapsed() >= THERMAL_REFRESH_INTERVAL {
                comps.refresh(true);
                *last_refresh = Instant::now();
            }
            // Prefer CPU/Package/Core thermal labels, fallback to highest reasonable reading.
            let preferred = comps
                .iter()
                .filter_map(|c| {
                    let temp = c.temperature()?;
                    if !(5.0..=130.0).contains(&temp) {
                        return None;
                    }
                    let label = c.label().to_ascii_lowercase();
                    let is_cpu = label.contains("cpu")
                        || label.contains("package")
                        || label.contains("tctl")
                        || label.contains("tdie")
                        || label.contains("coretemp")
                        || label.contains("core 0");
                    Some((is_cpu, temp))
                })
                .collect::<Vec<_>>();

            preferred
                .iter()
                .filter(|(is_cpu, _)| *is_cpu)
                .map(|(_, t)| *t)
                .fold(None::<f32>, |acc, t| Some(acc.map_or(t, |a| a.max(t))))
                .or_else(|| {
                    preferred
                        .iter()
                        .map(|(_, t)| *t)
                        .fold(None::<f32>, |acc, t| Some(acc.map_or(t, |a| a.max(t))))
                })
        } else {
            None
        };

        let thermal_warning = cpu_temp_celsius
            .map(|t| t >= thermal_threshold_c)
            .unwrap_or(false);

        HostTelemetry {
            cpu_usage_pct,
            cpu_cores,
            ram_used_mb,
            ram_total_mb,
            disk_free_gb: (disk_free_gb * 100.0).round() / 100.0,
            disk_total_gb: (disk_total_gb * 100.0).round() / 100.0,
            cpu_temp_celsius,
            thermal_warning,
            anti_sleep_active,
            timestamp: Utc::now(),
        }
    }

    /// Samples CPU% and RAM (MB) of a specific server JVM PID.
    pub fn sample_process(&self, pid: u32) -> (f32, u64) {
        if let Ok(mut sys) = self.system.lock() {
            let spid = Pid::from_u32(pid);
            sys.refresh_processes(ProcessesToUpdate::Some(&[spid]), true);
            if let Some(proc_info) = sys.process(spid) {
                let cpu = proc_info.cpu_usage();
                let mem_mb = proc_info.memory() / (1024 * 1024);
                return (cpu, mem_mb);
            }
        }
        (0.0, 0)
    }

    /// Computes safe recommended RAM bounds for a laptop/desktop so the OS + local Minecraft client never swap-thrash.
    pub fn recommended_ram_bounds_mb(&self) -> (u32, u32) {
        let total_mb = if let Ok(mut sys) = self.system.lock() {
            sys.refresh_memory();
            (sys.total_memory() / (1024 * 1024)) as u32
        } else {
            8192
        };

        // On <=20 GB laptops where users often host AND play Minecraft simultaneously, reserve at least
        // 35% or 4 GB for OS + desktop + client so Generational ZGC never hits swap.
        let reserve = if total_mb <= 20480 {
            ((total_mb * 35) / 100).max(4096)
        } else {
            (total_mb / 4).max(4096)
        };
        let safe_max = total_mb.saturating_sub(reserve).clamp(1024, 24576);
        let recommended = (safe_max / 2).clamp(2048, 6144).min(safe_max);
        (recommended, safe_max)
    }
}
