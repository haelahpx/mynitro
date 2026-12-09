use serde::Serialize;
use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::mem::MaybeUninit;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

pub const MAX_RPM: [u32; 2] = [8045, 7700];
pub const MIN_MANUAL: u8 = 30;
pub const HELPER_PATH: &str = "/usr/local/bin/kipas-nitro-helper";
const PROFILE_PATH: &str = "/sys/firmware/acpi/platform_profile";
const PROFILE_CHOICES_PATH: &str = "/sys/firmware/acpi/platform_profile_choices";

#[derive(Clone, Debug, Serialize)]
pub struct ProfileOption {
    pub key: &'static str,
    pub label: &'static str,
    pub ppd: &'static str,
}

pub const PROFILES: &[ProfileOption] = &[
    ProfileOption { key: "low-power", label: "Eco", ppd: "power-saver" },
    ProfileOption { key: "quiet", label: "Quiet", ppd: "power-saver" },
    ProfileOption { key: "balanced", label: "Normal", ppd: "balanced" },
    ProfileOption { key: "balanced-performance", label: "Performance", ppd: "performance" },
    ProfileOption { key: "performance", label: "Turbo", ppd: "performance" },
];

pub const GENERIC_PROFILES: &[ProfileOption] = &[
    ProfileOption { key: "power-saver", label: "Power Saver", ppd: "power-saver" },
    ProfileOption { key: "balanced", label: "Balanced", ppd: "balanced" },
    ProfileOption { key: "performance", label: "Performance", ppd: "performance" },
];

pub fn profile_def(key: &str) -> Option<&'static ProfileOption> {
    PROFILES
        .iter()
        .chain(GENERIC_PROFILES.iter())
        .find(|p| p.key == key)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CpuInfo {
    pub model: String,
    pub temp_c: Option<u32>,
    pub usage_pct: f32,
    pub freq_ghz: f32,
    pub load_1m: f32,
    pub cores: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub temp_c: Option<u32>,
    pub util_pct: Option<u32>,
    pub vram_used_mb: Option<u32>,
    pub vram_total_mb: Option<u32>,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FanInfo {
    pub cpu_rpm: u32,
    pub gpu_rpm: u32,
    pub cpu_max_rpm: u32,
    pub gpu_max_rpm: u32,
    pub manual: Option<[u8; 2]>,
    pub manual_supported: bool,
    pub sensor_available: bool,
    pub gpu_sensor_available: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub cached_bytes: u64,
    pub used_pct: f32,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DiskInfo {
    pub mount: String,
    pub device: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub used_pct: f32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct BatteryInfo {
    pub present: bool,
    pub capacity_pct: u32,
    pub status: String,
    pub ac_online: bool,
    pub cycle_count: Option<u32>,
    pub health_pct: Option<u32>,
    pub power_w: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct NetworkInfo {
    pub interface: String,
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub rx_total_bytes: u64,
    pub tx_total_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ProcessItem {
    pub pid: u32,
    pub user: String,
    pub name: String,
    pub state: String,
    pub cpu_pct: f32,
    pub mem_mb: f32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ListeningPort {
    pub port: u16,
    pub address: String,
    pub pid: Option<u32>,
    pub process: String,
    pub cmdline: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SystemMeta {
    pub hostname: String,
    pub distro: String,
    pub kernel: String,
    pub uptime_secs: u64,
    pub self_pid: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TelemetrySnapshot {
    pub meta: SystemMeta,
    pub cpu: CpuInfo,
    pub gpu: GpuInfo,
    pub fans: FanInfo,
    pub active_profile: String,
    pub available_profiles: Vec<ProfileOption>,
    pub memory: MemoryInfo,
    pub disks: Vec<DiskInfo>,
    pub nvme_temp_c: Option<u32>,
    pub battery: BatteryInfo,
    pub network: NetworkInfo,
    pub processes: Vec<ProcessItem>,
    pub total_processes: usize,
    pub listening_ports: Vec<ListeningPort>,
}

pub struct TelemetryCollector {
    prev_cpu: Option<(u64, u64)>,
    prev_net: Option<(Instant, u64, u64)>,
    tick: u64,
    cached_meta: SystemMeta,
    cached_cpu_model: String,
    cached_cpu_cores: usize,
    cached_profiles: Vec<ProfileOption>,
    has_acpi_profile: bool,
    manual_fan_supported: bool,
    cached_gpu: GpuInfo,
    cached_disks: Vec<DiskInfo>,
    cached_battery: BatteryInfo,
    cached_processes: Vec<ProcessItem>,
    cached_total_procs: usize,
    cached_ports: Vec<ListeningPort>,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let (model, cores) = read_cpu_model_and_cores();
        let acpi_choices = read_acpi_profile_choices();
        let has_acpi_profile = !acpi_choices.is_empty();
        let cached_profiles = if has_acpi_profile {
            acpi_choices
        } else if has_powerprofilesctl() {
            GENERIC_PROFILES.to_vec()
        } else {
            Vec::new()
        };

        Self {
            prev_cpu: read_cpu_stat_totals(),
            prev_net: None,
            tick: 0,
            cached_meta: read_system_meta(),
            cached_cpu_model: model,
            cached_cpu_cores: cores,
            cached_profiles,
            has_acpi_profile,
            manual_fan_supported: is_linuwu_sense_present(),
            cached_gpu: GpuInfo::default(),
            cached_disks: Vec::new(),
            cached_battery: BatteryInfo::default(),
            cached_processes: Vec::new(),
            cached_total_procs: 0,
            cached_ports: Vec::new(),
        }
    }

    pub fn collect(&mut self, include_processes: bool) -> TelemetrySnapshot {
        let cpu_usage = self.sample_cpu_usage();
        let cpu_temp = read_cpu_temp();
        let cpu_freq = read_cpu_freq_ghz();
        let load_1m = read_load_1m();
        let (rpm, sensor_available, gpu_sensor_available) = read_fan_rpm();
        let fan_setting = if self.manual_fan_supported {
            read_fan_setting()
        } else {
            None
        };
        let active_profile = if self.has_acpi_profile {
            read_profile()
        } else {
            read_ppd_profile()
        };
        let memory = read_memory();
        let nvme_temp_c = read_nvme_temp();
        let network = self.sample_network();
        self.cached_meta.uptime_secs = read_uptime_secs();

        if self.tick % 2 == 0 {
            self.cached_gpu = read_gpu_info();
            if include_processes {
                let (procs, total) = read_top_processes();
                self.cached_processes = procs;
                self.cached_total_procs = total;
            }
        }
        if self.tick % 3 == 0 {
            self.cached_disks = read_all_disks();
            self.cached_battery = read_battery();
            if include_processes {
                self.cached_ports = read_listening_ports();
            }
        }

        self.tick = self.tick.wrapping_add(1);

        TelemetrySnapshot {
            meta: self.cached_meta.clone(),
            cpu: CpuInfo {
                model: self.cached_cpu_model.clone(),
                temp_c: cpu_temp,
                usage_pct: cpu_usage,
                freq_ghz: cpu_freq,
                load_1m,
                cores: self.cached_cpu_cores,
            },
            gpu: self.cached_gpu.clone(),
            fans: FanInfo {
                cpu_rpm: rpm[0],
                gpu_rpm: rpm[1],
                cpu_max_rpm: MAX_RPM[0],
                gpu_max_rpm: MAX_RPM[1],
                manual: fan_setting.map(|(c, g)| [c, g]),
                manual_supported: self.manual_fan_supported,
                sensor_available,
                gpu_sensor_available,
            },
            active_profile,
            available_profiles: self.cached_profiles.clone(),
            memory,
            disks: self.cached_disks.clone(),
            nvme_temp_c,
            battery: self.cached_battery.clone(),
            network,
            processes: self.cached_processes.clone(),
            total_processes: self.cached_total_procs,
            listening_ports: self.cached_ports.clone(),
        }
    }

    fn sample_cpu_usage(&mut self) -> f32 {
        let Some((total, idle)) = read_cpu_stat_totals() else {
            return 0.0;
        };
        let pct = if let Some((prev_total, prev_idle)) = self.prev_cpu {
            let dt = total.saturating_sub(prev_total);
            let di = idle.saturating_sub(prev_idle);
            if dt > 0 {
                ((dt.saturating_sub(di)) as f32 / dt as f32 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        self.prev_cpu = Some((total, idle));
        pct
    }

    fn sample_network(&mut self) -> NetworkInfo {
        let (iface, rx, tx) = read_net_totals();
        let now = Instant::now();
        let (rx_bps, tx_bps) = if let Some((prev_t, prev_rx, prev_tx)) = self.prev_net {
            let dt = now.duration_since(prev_t).as_secs_f64();
            if dt > 0.1 {
                (
                    (rx.saturating_sub(prev_rx) as f64 / dt) as u64,
                    (tx.saturating_sub(prev_tx) as f64 / dt) as u64,
                )
            } else {
                (0, 0)
            }
        } else {
            (0, 0)
        };
        self.prev_net = Some((now, rx, tx));
        NetworkInfo {
            interface: iface,
            rx_bps,
            tx_bps,
            rx_total_bytes: rx,
            tx_total_bytes: tx,
        }
    }
}

fn read_trimmed(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn read_system_meta() -> SystemMeta {
    let hostname = read_trimmed("/etc/hostname");
    let kernel = read_trimmed("/proc/sys/kernel/osrelease");
    let mut distro = "Linux".to_string();
    if let Ok(os) = fs::read_to_string("/etc/os-release") {
        for line in os.lines() {
            if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                distro = val.trim_matches('"').to_string();
                break;
            }
        }
    }
    SystemMeta {
        hostname,
        distro,
        kernel,
        uptime_secs: read_uptime_secs(),
        self_pid: std::process::id(),
    }
}

fn read_uptime_secs() -> u64 {
    read_trimmed("/proc/uptime")
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

fn read_cpu_model_and_cores() -> (String, usize) {
    let Ok(text) = fs::read_to_string("/proc/cpuinfo") else {
        return ("CPU".to_string(), 1);
    };
    let mut model = String::new();
    let mut cores = 0usize;
    for line in text.lines() {
        if line.starts_with("processor") {
            cores += 1;
        } else if model.is_empty() && line.starts_with("model name") {
            if let Some((_, rhs)) = line.split_once(':') {
                model = rhs.trim().to_string();
            }
        }
    }
    if model.is_empty() {
        model = "CPU".to_string();
    }
    (model, cores.max(1))
}

fn read_cpu_stat_totals() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let first = text.lines().next()?;
    let nums: Vec<u64> = first
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let total: u64 = nums.iter().sum();
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    Some((total, idle))
}

fn read_cpu_freq_ghz() -> f32 {
    if let Ok(khz) =
        read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").parse::<f32>()
    {
        return khz / 1_000_000.0;
    }
    0.0
}

fn read_load_1m() -> f32 {
    read_trimmed("/proc/loadavg")
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0)
}

fn is_linuwu_sense_present() -> bool {
    let base = Path::new("/sys/module/linuwu_sense/drivers/platform:acer-wmi/acer-wmi");
    if let Ok(entries) = fs::read_dir(base) {
        for entry in entries.flatten() {
            if entry.path().join("fan_speed").exists() {
                return true;
            }
        }
    }
    false
}

/// Reads fan RPM from Acer WMI hwmon first, then falls back to any generic hwmon fan sensor.
/// Returns `([cpu_rpm, gpu_rpm], sensor_available, gpu_sensor_available)`.
pub fn read_fan_rpm() -> ([u32; 2], bool, bool) {
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return ([0, 0], false, false);
    };
    let mut fallback: Option<([u32; 2], bool)> = None;

    for entry in entries.flatten() {
        let dir = entry.path();
        let name = read_trimmed(dir.join("name"));
        let f1_path = dir.join("fan1_input");
        let f2_path = dir.join("fan2_input");
        if name.contains("acer") {
            let has_f2 = f2_path.exists();
            let f1 = read_trimmed(f1_path).parse().unwrap_or(0);
            let f2 = read_trimmed(f2_path).parse().unwrap_or(0);
            return ([f1, f2], true, has_f2);
        }
        if fallback.is_none() && (f1_path.exists() || f2_path.exists()) {
            let has_f2 = f2_path.exists();
            let f1 = read_trimmed(f1_path).parse().unwrap_or(0);
            let f2 = read_trimmed(f2_path).parse().unwrap_or(0);
            fallback = Some(([f1, f2], has_f2));
        }
    }

    match fallback {
        Some((rpm, has_f2)) => (rpm, true, has_f2),
        None => ([0, 0], false, false),
    }
}

pub fn read_fan_setting() -> Option<(u8, u8)> {
    let base = Path::new("/sys/module/linuwu_sense/drivers/platform:acer-wmi/acer-wmi");
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let fan_path = entry.path().join("fan_speed");
        if fan_path.exists() {
            let raw = read_trimmed(fan_path).replace(' ', "");
            let parts: Vec<&str> = raw.split(',').collect();
            if parts.len() == 2 {
                if let (Ok(c), Ok(g)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>()) {
                    if c == 0 && g == 0 {
                        return None;
                    }
                    return Some((c, g));
                }
            }
        }
    }
    None
}

fn read_cpu_temp() -> Option<u32> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    let mut primary: Option<u32> = None;
    let mut fallback: Option<u32> = None;

    for entry in entries.flatten() {
        let dir = entry.path();
        let name = read_trimmed(dir.join("name"));
        if let Ok(raw) = read_trimmed(dir.join("temp1_input")).parse::<u32>() {
            let c = raw / 1000;
            if c == 0 || c > 130 {
                continue;
            }
            if name.contains("coretemp")
                || name.contains("k10temp")
                || name.contains("zenpower")
                || name.contains("cpu")
            {
                primary = Some(primary.map_or(c, |m| m.max(c)));
            } else if name.contains("acpitz") || name.contains("thinkpad") || name.contains("dell") {
                fallback = Some(fallback.map_or(c, |m| m.max(c)));
            }
        }
    }
    primary.or(fallback)
}

fn read_nvme_temp() -> Option<u32> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = read_trimmed(dir.join("name"));
        if name.contains("nvme") || name.contains("drivetemp") {
            if let Ok(raw) = read_trimmed(dir.join("temp1_input")).parse::<u32>() {
                return Some(raw / 1000);
            }
        }
    }
    None
}

fn read_gpu_info() -> GpuInfo {
    // 1. Try NVIDIA via nvidia-smi
    if let Ok(out) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw,clocks.gr",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = text.lines().next() {
                let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 7 {
                    return GpuInfo {
                        name: parts[0].to_string(),
                        vendor: "NVIDIA".to_string(),
                        temp_c: parts[1].parse().ok(),
                        util_pct: parts[2].parse().ok(),
                        vram_used_mb: parts[3].parse().ok(),
                        vram_total_mb: parts[4].parse().ok(),
                        power_w: parts[5].parse().ok(),
                        clock_mhz: parts[6].parse().ok(),
                    };
                }
            }
        }
    }

    // 2. Fallback: AMD / Intel sysfs DRM metrics
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let dev = entry.path().join("device");
            let vendor = read_trimmed(dev.join("vendor"));
            let util_pct = read_trimmed(dev.join("gpu_busy_percent")).parse::<u32>().ok();
            let vram_used_mb = read_trimmed(dev.join("mem_info_vram_used"))
                .parse::<u64>()
                .ok()
                .map(|b| (b / (1024 * 1024)) as u32);
            let vram_total_mb = read_trimmed(dev.join("mem_info_vram_total"))
                .parse::<u64>()
                .ok()
                .map(|b| (b / (1024 * 1024)) as u32);

            let mut temp_c = None;
            let mut power_w = None;
            if let Ok(hwmons) = fs::read_dir(dev.join("hwmon")) {
                for hw in hwmons.flatten() {
                    let p = hw.path();
                    if temp_c.is_none() {
                        temp_c = read_trimmed(p.join("temp1_input"))
                            .parse::<u32>()
                            .ok()
                            .map(|t| t / 1000);
                    }
                    if power_w.is_none() {
                        power_w = read_trimmed(p.join("power1_average"))
                            .parse::<f32>()
                            .ok()
                            .map(|uw| uw / 1_000_000.0);
                    }
                }
            }

            if util_pct.is_some() || temp_c.is_some() || vram_total_mb.is_some() {
                let (vname, label) = match vendor.as_str() {
                    "0x1002" => ("AMD", "AMD Radeon Graphics"),
                    "0x8086" => ("Intel", "Intel Integrated Graphics"),
                    _ => ("GPU", "System GPU"),
                };
                return GpuInfo {
                    name: label.to_string(),
                    vendor: vname.to_string(),
                    temp_c,
                    util_pct,
                    vram_used_mb,
                    vram_total_mb,
                    power_w,
                    clock_mhz: None,
                };
            }
        }
    }

    GpuInfo {
        name: "Integrated Graphics".to_string(),
        vendor: "Generic".to_string(),
        ..Default::default()
    }
}

pub fn read_profile() -> String {
    read_trimmed(PROFILE_PATH)
}

fn read_acpi_profile_choices() -> Vec<ProfileOption> {
    read_trimmed(PROFILE_CHOICES_PATH)
        .split_whitespace()
        .filter_map(|name| profile_def(name).cloned())
        .collect()
}

const PPD_DBUS_ENDPOINTS: &[(&str, &str)] = &[
    (
        "org.freedesktop.UPower.PowerProfiles",
        "/org/freedesktop/UPower/PowerProfiles",
    ),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];

fn read_dbus_ppd_profile() -> Option<String> {
    for &(dest, obj) in PPD_DBUS_ENDPOINTS {
        if let Ok(out) = Command::new("busctl")
            .args(["get-property", dest, obj, dest, "ActiveProfile"])
            .output()
        {
            if out.status.success() {
                let raw = String::from_utf8_lossy(&out.stdout);
                if let Some(val) = raw.trim().strip_prefix("s ") {
                    let profile = val.trim_matches('"').to_string();
                    if !profile.is_empty() {
                        return Some(profile);
                    }
                }
            }
        }
    }
    None
}

fn set_dbus_ppd_profile(ppd: &str) -> Result<(), String> {
    let mut last_err = String::new();
    for &(dest, obj) in PPD_DBUS_ENDPOINTS {
        match Command::new("busctl")
            .args(["set-property", dest, obj, dest, "ActiveProfile", "s", ppd])
            .output()
        {
            Ok(o) if o.status.success() => return Ok(()),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                if !err.is_empty() {
                    last_err = err;
                }
            }
            Err(e) => last_err = format!("busctl unavailable: {e}"),
        }
    }
    Err(if last_err.is_empty() {
        "Failed to switch power profile via D-Bus PowerProfiles.".to_string()
    } else {
        last_err
    })
}

fn has_powerprofilesctl() -> bool {
    Command::new("powerprofilesctl")
        .arg("get")
        .output()
        .is_ok_and(|o| o.status.success())
        || read_dbus_ppd_profile().is_some()
}

fn read_ppd_profile() -> String {
    Command::new("powerprofilesctl")
        .arg("get")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(read_dbus_ppd_profile)
        .unwrap_or_default()
}

fn read_memory() -> MemoryInfo {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return MemoryInfo::default();
    };
    let mut mem_total = 0u64;
    let mut mem_avail = 0u64;
    let mut cached = 0u64;
    let mut buffers = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;

    for line in text.lines() {
        let mut it = line.split_whitespace();
        let key = it.next().unwrap_or("");
        let val = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1024;
        match key {
            "MemTotal:" => mem_total = val,
            "MemAvailable:" => mem_avail = val,
            "Cached:" => cached = val,
            "Buffers:" => buffers = val,
            "SwapTotal:" => swap_total = val,
            "SwapFree:" => swap_free = val,
            _ => {}
        }
    }

    let used = mem_total.saturating_sub(mem_avail);
    let pct = if mem_total > 0 {
        (used as f64 / mem_total as f64 * 100.0) as f32
    } else {
        0.0
    };

    MemoryInfo {
        total_bytes: mem_total,
        used_bytes: used,
        avail_bytes: mem_avail,
        cached_bytes: cached + buffers,
        used_pct: pct,
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_total.saturating_sub(swap_free),
    }
}

fn stat_disk(device: &str, mount: &str) -> Option<DiskInfo> {
    let c_path = CString::new(mount).ok()?;
    let mut stat = MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    let st = unsafe { stat.assume_init() };
    let frsize = st.f_frsize as u64;
    let total_bytes = (st.f_blocks as u64).saturating_mul(frsize);
    if total_bytes == 0 {
        return None;
    }
    let free_bytes = (st.f_bfree as u64).saturating_mul(frsize);
    let avail_bytes = (st.f_bavail as u64).saturating_mul(frsize);
    let used_bytes = total_bytes.saturating_sub(free_bytes);
    let denom = used_bytes.saturating_add(avail_bytes);
    let used_pct = if denom > 0 {
        (used_bytes as f64 / denom as f64 * 100.0) as f32
    } else {
        0.0
    };

    Some(DiskInfo {
        mount: mount.to_string(),
        device: device.to_string(),
        total_bytes,
        used_bytes,
        avail_bytes,
        used_pct,
    })
}

fn read_all_disks() -> Vec<DiskInfo> {
    let mut disks = Vec::new();
    let mut seen_devs = HashSet::new();

    if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
        for line in mounts.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 3 {
                continue;
            }
            let dev = parts[0];
            let mount = parts[1].replace("\\040", " ");
            if !dev.starts_with("/dev/") || dev.starts_with("/dev/loop") {
                continue;
            }
            if mount.starts_with("/var/lib/snapd") || mount.starts_with("/snap") {
                continue;
            }
            if !seen_devs.insert(dev.to_string()) {
                continue;
            }
            if let Some(d) = stat_disk(dev, &mount) {
                disks.push(d);
            }
        }
    }

    disks.sort_by(|a, b| {
        let a_root = a.mount == "/";
        let b_root = b.mount == "/";
        b_root.cmp(&a_root).then_with(|| a.mount.cmp(&b.mount))
    });
    disks
}

fn read_battery() -> BatteryInfo {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return BatteryInfo::default();
    };
    let mut info = BatteryInfo::default();

    for entry in entries.flatten() {
        let dir = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("AC") || name.starts_with("ADP") {
            if read_trimmed(dir.join("online")) == "1" {
                info.ac_online = true;
            }
        } else if name.starts_with("BAT") {
            info.present = true;
            info.capacity_pct = read_trimmed(dir.join("capacity")).parse().unwrap_or(0);
            info.status = read_trimmed(dir.join("status"));
            info.cycle_count = read_trimmed(dir.join("cycle_count")).parse().ok();
            info.power_w = read_trimmed(dir.join("power_now"))
                .parse::<f32>()
                .ok()
                .map(|uw| uw / 1_000_000.0);

            let full = read_trimmed(dir.join("energy_full"))
                .parse::<f32>()
                .or_else(|_| read_trimmed(dir.join("charge_full")).parse::<f32>());
            let design = read_trimmed(dir.join("energy_full_design"))
                .parse::<f32>()
                .or_else(|_| read_trimmed(dir.join("charge_full_design")).parse::<f32>());
            if let (Ok(f), Ok(d)) = (full, design) {
                if d > 0.0 {
                    info.health_pct = Some(((f / d * 100.0).round() as u32).min(100));
                }
            }
        }
    }
    info
}

fn read_net_totals() -> (String, u64, u64) {
    let Ok(text) = fs::read_to_string("/proc/net/dev") else {
        return ("—".to_string(), 0, 0);
    };
    let mut best_iface = "—".to_string();
    let mut best_traffic = 0u64;
    let mut total_rx = 0u64;
    let mut total_tx = 0u64;

    for line in text.lines().skip(2) {
        let Some((iface_raw, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface_raw.trim();
        if iface == "lo"
            || iface.starts_with("docker")
            || iface.starts_with("veth")
            || iface.starts_with("br-")
            || iface.starts_with("virbr")
        {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse::<u64>().ok())
            .collect();
        if cols.len() >= 9 {
            let rx = cols[0];
            let tx = cols[8];
            total_rx = total_rx.saturating_add(rx);
            total_tx = total_tx.saturating_add(tx);
            if rx + tx >= best_traffic {
                best_traffic = rx + tx;
                best_iface = iface.to_string();
            }
        }
    }
    (best_iface, total_rx, total_tx)
}

fn read_top_processes() -> (Vec<ProcessItem>, usize) {
    let out = Command::new("ps")
        .args(["-eo", "pid,user,stat,%cpu,rss,comm", "--sort=-%cpu", "--no-headers"])
        .output();
    let Ok(out) = out else {
        return (Vec::new(), 0);
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let total = text.lines().count();
    let items = text
        .lines()
        .take(50)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let user = parts.next()?.to_string();
            let state = parts.next()?.to_string();
            let cpu_pct = parts.next()?.parse().ok()?;
            let rss_kb = parts.next()?.parse::<f32>().ok()?;
            let name = parts.collect::<Vec<_>>().join(" ");
            Some(ProcessItem {
                pid,
                user,
                name,
                state,
                cpu_pct,
                mem_mb: rss_kb / 1024.0,
            })
        })
        .collect();
    (items, total)
}

fn read_cmdline(pid: u32) -> String {
    let Ok(bytes) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return String::new();
    };
    let s = bytes
        .split(|&b| b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).to_string())
        .collect::<Vec<_>>()
        .join(" ");
    if s.chars().count() > 110 {
        let mut clipped: String = s.chars().take(109).collect();
        clipped.push('…');
        clipped
    } else {
        s
    }
}

fn read_listening_ports() -> Vec<ListeningPort> {
    let Ok(out) = Command::new("ss").args(["-tlnpH"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut seen: std::collections::HashSet<(u16, Option<u32>)> = std::collections::HashSet::new();
    let mut ports = Vec::new();

    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let local = cols[3];
        let Some((addr_raw, port_str)) = local.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        let address = addr_raw
            .trim_matches(|c| c == '[' || c == ']')
            .split('%')
            .next()
            .unwrap_or(addr_raw)
            .to_string();

        let proc_col = if cols.len() >= 6 {
            cols[5..].join(" ")
        } else {
            String::new()
        };

        let mut process = String::new();
        let mut pid: Option<u32> = None;
        if let Some(q1) = proc_col.find("((\"") {
            let rest = &proc_col[q1 + 3..];
            if let Some(q2) = rest.find('"') {
                process = rest[..q2].to_string();
            }
        }
        if let Some(p_idx) = proc_col.find("pid=") {
            let digits: String = proc_col[p_idx + 4..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            pid = digits.parse::<u32>().ok();
        }

        if !seen.insert((port, pid)) {
            continue;
        }
        let cmdline = pid.map(read_cmdline).unwrap_or_default();
        ports.push(ListeningPort {
            port,
            address,
            pid,
            process,
            cmdline,
        });
    }

    ports.sort_by_key(|p| p.port);
    ports
}

pub fn kill_process(pid: u32, force: bool) -> Result<(), String> {
    if pid <= 1 {
        return Err("Refusing to terminate critical system process (PID 1).".to_string());
    }
    if pid == std::process::id() {
        return Err("Refusing to terminate MyNitro itself.".to_string());
    }
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    let res = unsafe { libc::kill(pid as libc::pid_t, sig) };
    if res == 0 {
        Ok(())
    } else {
        let err = std::io::Error::last_os_error();
        Err(format!("Unable to terminate PID {pid}: {err}"))
    }
}

pub fn run_helper(args: &[&str]) -> Result<(), String> {
    if !Path::new(HELPER_PATH).exists() {
        return Err("Fan helper not installed. Run: sudo ./scripts/setup.sh".to_string());
    }
    let output = Command::new("pkexec")
        .arg(HELPER_PATH)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute pkexec: {e}"))?;

    if output.status.success() {
        return Ok(());
    }

    let code = output.status.code().unwrap_or(-1);
    if code == 2 && args.first() == Some(&"profile") {
        return Err("Helper is outdated. Run: sudo ./scripts/setup.sh".to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        Err(format!("Helper command failed (exit code {code})"))
    } else {
        Err(stderr)
    }
}

pub fn set_fan_speed(cpu: u8, gpu: u8) -> Result<(), String> {
    if !is_linuwu_sense_present() {
        return Err("Manual fan control requires the linuwu_sense driver (Acer Nitro/Predator).".to_string());
    }
    let c = cpu.to_string();
    let g = gpu.to_string();
    run_helper(&[&c, &g])
}

pub fn set_profile(name: &str) -> Result<(), String> {
    let ppd = profile_def(name).map_or(name, |d| d.ppd);
    let ppd_res = Command::new("powerprofilesctl")
        .args(["set", ppd])
        .output();

    // If ACPI platform_profile is present and helper exists, sync it too
    if Path::new(PROFILE_PATH).exists() && Path::new(HELPER_PATH).exists() {
        if let Some(def) = PROFILES.iter().find(|p| p.key == name) {
            return run_helper(&["profile", def.key]);
        }
    }

    match ppd_res {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            if set_dbus_ppd_profile(ppd).is_ok() {
                return Ok(());
            }
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            Err(if err.is_empty() {
                "Failed to switch power profile via powerprofilesctl.".to_string()
            } else {
                err
            })
        }
        Err(e) => set_dbus_ppd_profile(ppd)
            .map_err(|dbus_err| format!("powerprofilesctl unavailable ({e}); {dbus_err}")),
    }
}
