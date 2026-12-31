use sysinfo::{Disks, Pid, ProcessesToUpdate, System};

#[derive(Debug, Clone, Default)]
pub struct SystemMetrics {
    pub cpu_usage_pct: f32,
    pub memory_usage_pct: f32,
    pub disk_usage_pct: f32,
    pub process_rss_mib: f64,
}

pub struct SystemMonitor {
    sys: System,
    disks: Disks,
    pid: Pid,
}

impl SystemMonitor {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        let pid = Pid::from_u32(std::process::id());
        Self { sys, disks, pid }
    }

    pub fn sample(&mut self) -> SystemMetrics {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys
            .refresh_processes(ProcessesToUpdate::Some(&[self.pid]), false);
        self.disks.refresh(false);

        let cpu_usage_pct = self.sys.global_cpu_usage().clamp(0.0, 100.0);

        let total_mem = self.sys.total_memory().max(1) as f64;
        let used_mem = self.sys.used_memory() as f64;
        let memory_usage_pct = ((used_mem / total_mem) * 100.0) as f32;

        let (mut total_disk, mut avail_disk) = (0u64, 0u64);
        for d in self.disks.list() {
            total_disk = total_disk.saturating_add(d.total_space());
            avail_disk = avail_disk.saturating_add(d.available_space());
        }
        let disk_usage_pct = if total_disk > 0 {
            (((total_disk.saturating_sub(avail_disk)) as f64 / total_disk as f64) * 100.0) as f32
        } else {
            0.0
        };

        let process_rss_mib = self
            .sys
            .process(self.pid)
            .map(|p| p.memory() as f64 / (1024.0 * 1024.0))
            .unwrap_or(0.0);

        SystemMetrics {
            cpu_usage_pct,
            memory_usage_pct,
            disk_usage_pct,
            process_rss_mib,
        }
    }
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self::new()
    }
}
