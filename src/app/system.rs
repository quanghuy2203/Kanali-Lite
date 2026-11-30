//! Lightweight host telemetry and opt-in RGB ownership helpers.
use kanali_rs::config::{LightingInfo, Telemetry};
use serde::Deserialize;
use std::{os::windows::process::CommandExt, process::Command};
use windows::Win32::{
    Foundation::FILETIME,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};
use wmi::{COMLibrary, WMIConnection};

const HIDDEN: u32 = 0x0800_0000;

pub struct Monitor {
    ticks: Option<(u64, u64)>,
    nvml: Option<nvml_wrapper::Nvml>,
    pub lighting: LightingInfo,
}

impl Monitor {
    pub fn new() -> Self {
        let nvml = nvml_wrapper::Nvml::init().ok();
        Self {
            ticks: None,
            nvml,
            lighting: scan_lighting(),
        }
    }

    pub fn sample(&mut self) -> Telemetry {
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let tick = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        let now = if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
            .is_ok()
        {
            Some((tick(idle), tick(kernel).saturating_add(tick(user))))
        } else {
            None
        };
        let cpu = now
            .and_then(|n| {
                self.ticks.replace(n).map(|p| {
                    let total = n.1.saturating_sub(p.1);
                    let busy = total.saturating_sub(n.0.saturating_sub(p.0));
                    if total == 0 {
                        0
                    } else {
                        (busy.saturating_mul(100) / total).min(100) as u8
                    }
                })
            })
            .unwrap_or(0);
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let memory = if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
            mem.dwMemoryLoad as u8
        } else {
            0
        };
        let mut out = Telemetry {
            cpu,
            memory,
            memory_used_gb: (mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys)) as f32
                / 1_073_741_824.0,
            memory_total_gb: mem.ullTotalPhys as f32 / 1_073_741_824.0,
            memory_available_gb: mem.ullAvailPhys as f32 / 1_073_741_824.0,
            cpu_threads: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(0),
            uptime_seconds: unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
                / 1000,
            ..Default::default()
        };
        if let Some(nv) = &self.nvml {
            use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
            if let Ok(g) = nv.device_by_index(0) {
                out.gpu = g
                    .utilization_rates()
                    .map(|v| v.gpu.min(100) as u8)
                    .unwrap_or(0);
                out.gpu_temp = g.temperature(TemperatureSensor::Gpu).ok();
                out.gpu_power_w = g.power_usage().ok().map(|v| v as f32 / 1000.0);
                if let Ok(m) = g.memory_info() {
                    out.gpu_memory_used_gb = Some(m.used as f32 / 1_073_741_824.0);
                    out.gpu_memory_total_gb = Some(m.total as f32 / 1_073_741_824.0);
                }
                out.gpu_clock_mhz = g.clock_info(Clock::Graphics).ok();
                out.gpu_memory_clock_mhz = g.clock_info(Clock::Memory).ok();
                out.gpu_fan = g.fan_speed(0).ok();
            }
        }
        out
    }

    pub fn refresh_lighting(&mut self) {
        self.lighting = scan_lighting();
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Memory {
    manufacturer: Option<String>,
    part_number: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Video {
    name: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PnpEntity {
    device_id: Option<String>,
}

fn service_running(name: &str) -> bool {
    Command::new("sc.exe")
        .args(["query", name])
        .creation_flags(HIDDEN)
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("RUNNING"))
}

pub fn scan_lighting() -> LightingInfo {
    let mut info = LightingInfo {
        // Do not initialize NVAPI while polling status. Enumerating the GPU
        // periodically can introduce a visible frametime spike in games.
        openrgb_available: false,
        ..Default::default()
    };
    info.lconnect_running =
        service_running("LConnectService") || service_running("LConnectServiceWatcher");
    info.exclusive = !info.lconnect_running;
    if let Ok(com) = COMLibrary::new() {
        if let Ok(db) = WMIConnection::new(com.into()) {
            if let Ok(rows) =
                db.raw_query::<Memory>("SELECT Manufacturer,PartNumber FROM Win32_PhysicalMemory")
            {
                let mut names: Vec<String> = rows
                    .into_iter()
                    .filter_map(|r| {
                        let m = r.manufacturer.unwrap_or_default().trim().to_string();
                        let p = r.part_number.unwrap_or_default().trim().to_string();
                        (!m.is_empty() || !p.is_empty())
                            .then(|| format!("{m} {p}").trim().to_string())
                    })
                    .collect();
                names.sort();
                names.dedup();
                info.ram = names.join(" · ");
            }
            if let Ok(rows) = db.raw_query::<Video>("SELECT Name FROM Win32_VideoController") {
                info.gpu = rows
                    .into_iter()
                    .filter_map(|r| r.name)
                    .find(|n| n.to_ascii_lowercase().contains("nvidia"))
                    .unwrap_or_default();
            }
            if let Ok(rows) = db.raw_query::<PnpEntity>("SELECT DeviceID FROM Win32_PnPEntity") {
                for id in rows.into_iter().filter_map(|r| r.device_id) {
                    let id = id.to_ascii_uppercase();
                    info.lian_wireless |= id.contains("VID_0416&PID_8040");
                    info.openrgb_available |= id.contains("VEN_10DE&DEV_2782&SUBSYS_169619DA");
                }
            }
        }
    }
    info.message = if info.lconnect_running {
        "L-Connect đang giữ quyền điều khiển RGB"
    } else if info.openrgb_available {
        "Sẵn sàng điều khiển độc quyền"
    } else {
        "Không tìm thấy Zotac GPU qua driver NVIDIA"
    }
    .into();
    info
}

fn sc(action: &str, name: &str) -> Result<(), String> {
    let o = Command::new("sc.exe")
        .args([action, name])
        .creation_flags(HIDDEN)
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr)
            .trim()
            .to_string()
            .if_empty("Cần chạy Kanali bằng quyền quản trị"))
    }
}

trait Empty {
    fn if_empty(self, fallback: &str) -> String;
}
impl Empty for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.into()
        } else {
            self
        }
    }
}

pub fn take_over_and_off() -> Result<String, String> {
    stop_lconnect()?;
    let gpu = gpu_apply("off", "000000", 50, 0);
    let ram = lexar_ram_off();

    match (gpu, ram) {
        (Ok(()), Ok(())) => Ok(
            "Đã tắt LED Zotac GPU và RAM Lexar; L-Connect vẫn được giữ ở trạng thái tắt".into(),
        ),
        (Ok(()), Err(e)) => Err(format!("GPU đã tắt, RAM Lexar chưa tắt: {e}")),
        (Err(e), Ok(())) => Err(format!("RAM đã nhận lệnh, GPU Zotac: {e}")),
        (Err(gpu), Err(ram)) => Err(format!("GPU: {gpu}; RAM: {ram}")),
    }
}

fn stop_lconnect() -> Result<(), String> {
    if service_running("LConnectServiceWatcher") { sc("stop", "LConnectServiceWatcher")?; }
    if service_running("LConnectService") { sc("stop", "LConnectService")?; }
    let _ = Command::new("taskkill.exe").args(["/IM", "L-Connect 3.exe", "/F"])
        .creation_flags(HIDDEN).output();
    Ok(())
}

fn gpu_apply(effect: &str, color: &str, speed: u8, brightness: u8) -> Result<(), String> {
    crate::zotac_direct::apply(effect, color, speed, brightness)
}

pub fn apply_lighting(action: &str) -> Result<String, String> {
    let fields: Vec<&str> = action.split('|').collect();
    if !matches!(fields.len(), 4 | 6) || fields[0] != "lighting" { return Err("Lệnh ánh sáng không hợp lệ".into()); }
    let (target, effect, color) = (fields[1], fields[2], fields[3]);
    let speed = fields.get(4).and_then(|v| v.parse::<u8>().ok()).unwrap_or(50).clamp(1, 100);
    let brightness = fields.get(5).and_then(|v| v.parse::<u8>().ok()).unwrap_or(100).min(100);
    let lian_only = matches!(target, "fans" | "strimer" | "lian");
    let gpu_only = target == "gpu" && matches!(effect,
        "gpu_wink" | "gpu_flash" | "gpu_random" | "gpu_slide" |
        "gpu_rainbow" | "gpu_marquee" | "gpu_drip" | "gpu_path");
    let common_effect = matches!(effect, "off" | "static" | "breathing" | "rainbow" | "cycle" | "comet" | "strobe" | "breathing_rainbow" | "comet_rainbow");
    let known_effect = common_effect
        || gpu_only
        || (lian_only && effect == "wave");
    if !known_effect || color.len() != 6 || !color.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Hiệu ứng hoặc màu không hợp lệ".into());
    }
    if matches!(target, "fans" | "strimer" | "lian") {
        return lian_apply(target, effect, color, speed, brightness);
    }
    stop_lconnect()?;
    let dimmed = dim_color(color, brightness)?;
    match target {
        "ram" => ram_apply(effect, &dimmed, speed)?,
        "gpu" => gpu_apply(effect, color, speed, brightness)?,
        "all" => {
            // Always address both controllers. A delayed Lexar confirmation
            // must not prevent the independent direct Zotac command.
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
            let (ram, gpu) = std::thread::scope(|scope| {
                let gate = barrier.clone();
                let ram = scope.spawn(move || { gate.wait(); ram_apply(effect, &dimmed, speed) });
                let gate = barrier.clone();
                let gpu = scope.spawn(move || { gate.wait(); gpu_apply(effect, color, speed, brightness) });
                (ram.join().unwrap_or_else(|_| Err("luồng RAM bị dừng".into())), gpu.join().unwrap_or_else(|_| Err("luồng GPU bị dừng".into())))
            });
            match (ram, gpu) {
                (Ok(()), Ok(())) => (),
                (Err(ram), Ok(())) => return Err(format!("GPU đã nhận lệnh; RAM: {ram}")),
                (Ok(()), Err(gpu)) => return Err(format!("RAM đã nhận lệnh; GPU: {gpu}")),
                (Err(ram), Err(gpu)) => return Err(format!("RAM: {ram}; GPU: {gpu}")),
            }
        }
        "everything" => {
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            let (ram, gpu, lian) = std::thread::scope(|scope| {
                let gate = barrier.clone();
                let ram = scope.spawn(move || { gate.wait(); ram_apply(effect, &dimmed, speed) });
                let gate = barrier.clone();
                let gpu = scope.spawn(move || { gate.wait(); gpu_apply(effect, color, speed, brightness) });
                let gate = barrier.clone();
                let lian = scope.spawn(move || lian_apply_synchronized("lian", effect, color, speed, brightness, &gate));
                (ram.join().unwrap_or_else(|_| Err("luồng RAM bị dừng".into())), gpu.join().unwrap_or_else(|_| Err("luồng GPU bị dừng".into())), lian.join().unwrap_or_else(|_| Err("luồng L-Wireless bị dừng".into())))
            });
            let mut errors = Vec::new();
            if let Err(e) = ram { errors.push(format!("RAM: {e}")); }
            if let Err(e) = gpu { errors.push(format!("GPU: {e}")); }
            if let Err(e) = lian { errors.push(format!("L-Wireless: {e}")); }
            if !errors.is_empty() { return Err(errors.join("; ")); }
        }
        _ => return Err("Thiết bị ánh sáng không hợp lệ".into()),
    }
    let label = match effect {
        "off" => "Tắt", "breathing" => "Nhịp thở", "rainbow" => "Cầu vồng",
        "cycle" => "Chuyển màu", "strobe" => "Chớp", "comet" => "Sao băng",
        "breathing_rainbow" => "Cầu vồng thở", "comet_rainbow" => "Sao băng cầu vồng",
        "gpu_wink" => "Nhấp nháy", "gpu_flash" => "Chớp vùng",
        "gpu_random" => "Màu ngẫu nhiên", "gpu_slide" => "Trượt sáng",
        "gpu_rainbow" => "Dải cầu vồng", "gpu_marquee" => "Đèn chạy",
        "gpu_drip" => "Giọt sáng", "gpu_path" => "Đường quang phổ", _ => "Tĩnh"
    };
    Ok(format!("Đã áp dụng {label} cho {} · L-Connect vẫn tắt", match target { "ram" => "RAM", "gpu" => "GPU", _ => "RAM + GPU" }))
}

fn dim_color(color: &str, brightness: u8) -> Result<String, String> {
    let value = u32::from_str_radix(color, 16).map_err(|_| "Màu RGB không hợp lệ")?;
    let level = brightness.min(100) as u32;
    let channel = |shift| (((value >> shift) & 0xff_u32) * level / 100_u32) as u8;
    Ok(format!("{:02X}{:02X}{:02X}", channel(16), channel(8), channel(0)))
}

fn lian_apply(target: &str, effect: &str, color: &str, speed: u8, brightness: u8) -> Result<String, String> {
    // L-Connect owns the WinUSB handle while its service is running. Release
    // both services, then write the native SLV3 RF frames ourselves.
    let _ = sc("stop", "LConnectServiceWatcher");
    let _ = sc("stop", "LConnectService");
    crate::lian_direct::apply(target, effect, color, speed, brightness)
}

fn lian_apply_synchronized(target: &str, effect: &str, color: &str, speed: u8, brightness: u8, ready: &std::sync::Barrier) -> Result<String, String> {
    let _ = sc("stop", "LConnectServiceWatcher");
    let _ = sc("stop", "LConnectService");
    crate::lian_direct::apply_synchronized(target, effect, color, speed, brightness, ready)
}

fn lexar_ram_off() -> Result<(), String> {
    ram_apply("off", "FF0000", 50)
}

const ENE_HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kanali-ene-helper.exe"));

fn ram_apply(effect: &str, color: &str, speed: u8) -> Result<(), String> {
    // The embedded 32-bit helper talks to the signed ENE SMBus driver used by
    // these DIMMs. Keep the known-good Lexar UI bridge as an automatic fallback
    // for development builds or if hardware verification ever fails.
    match ene_ram_apply(effect, color, speed) {
        Ok(()) => Ok(()),
        Err(direct) => lexar_ram_apply_confirmed(effect, color)
            .map_err(|legacy| format!("ENE trực tiếp: {direct}; Lexar fallback: {legacy}")),
    }
}

fn ene_ram_apply(effect: &str, color: &str, speed: u8) -> Result<(), String> {
    use std::io::Write;
    if ENE_HELPER.is_empty() { return Err("bản build không chứa ENE helper".into()); }
    let dll = std::path::Path::new(r"C:\Program Files\ENE\Aac_ENE_DRAM_RGB_AIO\x86\MsIo32_ENE.dll");
    if !dll.is_file() { install_ene_driver()?; }
    if !dll.is_file() { return Err("driver ENE chính hãng chưa được cài đặt".into()); }
    let tools = kanali_rs::config::data_dir().join("tools");
    std::fs::create_dir_all(&tools).map_err(|e| e.to_string())?;
    let helper = tools.join("kanali-ene-helper.exe");
    let needs_write = std::fs::read(&helper).map(|v| v != ENE_HELPER).unwrap_or(true);
    if needs_write {
        let mut tmp = tempfile::NamedTempFile::new_in(&tools).map_err(|e| e.to_string())?;
        tmp.write_all(ENE_HELPER).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&helper);
        tmp.persist(&helper).map_err(|e| e.to_string())?;
    }
    // Never let the vendor GUI and the direct helper write the same bus at the
    // same time. The helper initializes and shuts down the driver per command.
    let _ = Command::new("taskkill.exe").args(["/IM", "Gaming.exe", "/F"])
        .creation_flags(HIDDEN).output();
    let output = Command::new(&helper).arg(effect).arg(color).arg(speed.to_string()).arg(dll)
        .creation_flags(HIDDEN).output().map_err(|e| e.to_string())?;
    if output.status.success() { Ok(()) } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string().if_empty("ENE helper không xác nhận lệnh"))
    }
}

fn install_ene_driver() -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek, Write};
    const URL: &str = "https://www-oss.lexar.com/lexar/files/2024-05-29/24b39fd7c65c43beb74b31433ab2858b.zip";
    const SHA256: &str = "8444eaafd7b67987c45600b6d2bd1bc1f3190ca5c627bea7d4ff1f3f7ea10730";
    let response = ureq::get(URL).timeout(std::time::Duration::from_secs(120)).call()
        .map_err(|e| format!("không tải được driver RAM chính thức từ Lexar: {e}"))?;
    let mut archive = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut reader = response.into_reader().take(16 * 1024 * 1024);
    let mut hash = Sha256::new();
    let mut size = 0usize;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        size += n;
        archive.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        hash.update(&buffer[..n]);
    }
    if size == 0 || format!("{:x}", hash.finalize()) != SHA256 {
        return Err("gói driver Lexar sai SHA-256 hoặc tải chưa đủ".into());
    }
    archive.rewind().map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(archive).map_err(|e| e.to_string())?;
    let name = zip.file_names().find(|n| n.to_ascii_lowercase().ends_with(".exe"))
        .ok_or("gói Lexar không chứa bộ cài")?.to_owned();
    let mut entry = zip.by_name(&name).map_err(|e| e.to_string())?;
    let mut setup = tempfile::Builder::new().suffix(".exe").tempfile()
        .map_err(|e| e.to_string())?;
    std::io::copy(&mut entry, &mut setup).map_err(|e| e.to_string())?;
    setup.flush().map_err(|e| e.to_string())?;
    let status = Command::new(setup.path())
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
        .creation_flags(HIDDEN).status().map_err(|e| e.to_string())?;
    if !status.success() { return Err(format!("bộ cài Lexar trả về mã {status}")); }

    // The official package wraps the signed ENE driver in a separate setup.
    // Preserve that component, remove the Lexar GUI, then install only ENE so
    // Kanali remains the sole lighting application.
    let aac_source = std::path::Path::new(r"C:\Program Files (x86)\Lexar RGB Sync\Aac\AacSetupAIO.exe");
    let uninstaller = std::path::Path::new(r"C:\Program Files (x86)\Lexar RGB Sync\unins000.exe");
    if !aac_source.is_file() || !uninstaller.is_file() {
        return Err("bộ cài Lexar thiếu thành phần ENE độc lập".into());
    }
    let mut aac = tempfile::Builder::new().suffix(".exe").tempfile().map_err(|e| e.to_string())?;
    std::io::copy(&mut std::fs::File::open(aac_source).map_err(|e| e.to_string())?, &mut aac)
        .map_err(|e| e.to_string())?;
    aac.flush().map_err(|e| e.to_string())?;
    let _ = Command::new("taskkill.exe").args(["/IM", "Gaming.exe", "/F"])
        .creation_flags(HIDDEN).output();
    let removed = Command::new(uninstaller)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .creation_flags(HIDDEN).status().map_err(|e| e.to_string())?;
    if !removed.success() { return Err(format!("không gỡ được giao diện Lexar ({removed})")); }
    let installed = Command::new(aac.path()).arg("-install")
        .creation_flags(HIDDEN).status().map_err(|e| e.to_string())?;
    if installed.success() { Ok(()) } else { Err(format!("bộ cài ENE trả về mã {installed}")) }
}

fn lexar_ram_apply_confirmed(effect: &str, color: &str) -> Result<(), String> {
    lexar_ram_apply(effect, color)?;
    if effect == "static" {
        // The vendor bridge only commits the second DIMM after a complete
        // second transaction on this kit. Two Apply clicks in one session do
        // not work (verified on v0.2.49), so keep the hardware-confirmed path.
        std::thread::sleep(std::time::Duration::from_millis(120));
        lexar_ram_apply(effect, color)?;
    }
    Ok(())
}

fn ram_effect_matches(config: &str, effect: &str, color: &str) -> bool {
    let Some(value) = config.lines().find_map(|line| line.strip_prefix("EffectInfo0=")) else {
        return false;
    };
    let mode = match effect { "breathing" => "02", "rainbow" => "05", _ => "01" };
    if !value.starts_with(mode) { return false; }
    if effect == "rainbow" { return true; }
    if value.len() < 40 || color.len() != 6 { return false; }
    // Lexar persists palette colors as RRGGBB00. Treating this as BGR made a
    // successful write look like a failure, so Kanali unnecessarily repeated
    // the complete (slow) SMBus transaction.
    let expected = format!("{}00", color.to_ascii_uppercase());
    value[32..40].eq_ignore_ascii_case(&expected)
}

fn lexar_ram_apply(effect: &str, color: &str) -> Result<(), String> {
    use windows::{
        core::HSTRING,
        Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                FindWindowW, GetDlgItem, SendMessageW, ShowWindow, BM_CLICK, SW_HIDE,
            },
        },
    };
    let bridge = ensure_lexar_bridge()?;
    let config =
        std::path::PathBuf::from(std::env::var_os("APPDATA").ok_or("Không tìm thấy APPDATA")?)
            .join("Lexar RGB Sync")
            .join("config");
    let exe = bridge.join("Gaming.exe");

    // A first launch creates the vendor protocol configuration and discovers
    // the physical DIMMs.  The bridge lives under Kanali, not Program Files.
    if !config.is_file() {
        Command::new(&exe)
            .current_dir(&bridge)
            .creation_flags(HIDDEN)
            .spawn()
            .map_err(|e| format!("Không khởi tạo được bridge RAM: {e}"))?;
        for _ in 0..80 {
            if config.is_file() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    let text = std::fs::read_to_string(&config)
        .map_err(|e| format!("Bridge RAM chưa nhận được DIMM Lexar: {e}"))?;
    let backup = config.with_extension("kanali-backup");
    if !backup.exists() {
        std::fs::copy(&config, &backup).map_err(|e| e.to_string())?;
    }
    let title = HSTRING::from("Lexar RGB Sync_Config");
    if unsafe { FindWindowW(None, &title) }.is_err() {
        Command::new(&exe)
            .current_dir(&bridge)
            .creation_flags(HIDDEN)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    let started = std::time::Instant::now();
    let window = loop {
        if let Ok(hwnd) = unsafe { FindWindowW(None, &title) } {
            break hwnd;
        }
        if started.elapsed() > std::time::Duration::from_secs(12) {
            return Err("Lexar RGB Sync không mở được cửa sổ điều khiển".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    };
    // Restore the original v0.2.29 path that was confirmed on this hardware:
    // drive Lexar's real controls and let its resident bridge program SMBus.
    let click = |id: i32| -> Result<(), String> {
        let button = unsafe { GetDlgItem(window, id) }
            .map_err(|_| format!("Bridge RAM thiếu nút điều khiển {id}"))?;
        unsafe { SendMessageW(button, BM_CLICK, WPARAM(0), LPARAM(0)); }
        Ok(())
    };
    let is_off = text.lines().any(|line| line == "led_sw=0");
    if effect == "off" {
        if !is_off { click(18_310_624)?; }
    } else {
        if is_off {
            // Lexar needs this settling period after LED power-on. Shortening
            // it caused the vendor bridge to discard the following effect.
            click(18_310_624)?;
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        // Always return to the profile's SYNC page before changing an
        // effect. Otherwise Lexar can leave one DIMM selected internally:
        // the first Apply updates only EffectInfo0 and a second user click is
        // needed before the color reaches EffectInfo1.
        click(18_320_448)?;
            std::thread::sleep(std::time::Duration::from_millis(35));
        click(match effect {
            "breathing" => 18_324_272,
            "rainbow" => 18_326_144,
            _ => 18_323_648,
        })?;
        let palette = ["FF0000", "FFFF00", "00FF00", "00FFFF", "0000FF"];
        let wanted = u32::from_str_radix(color, 16).unwrap_or(0);
        let channel = |value: u32, shift: u32| ((value >> shift) & 0xff) as i32;
        let nearest = palette.iter().enumerate().min_by_key(|(_, candidate)| {
            let value = u32::from_str_radix(candidate, 16).unwrap_or(0);
            [16, 8, 0].into_iter().map(|shift| {
                let delta = channel(wanted, shift) - channel(value, shift);
                delta * delta
            }).sum::<i32>()
        }).map(|(index, _)| index).unwrap_or(0);
        let palette_id = 18_337_120 + nearest as i32 * 512;
        if effect == "static" {
            let program_static = || -> Result<(), String> {
                for led in [1, 2, 3, 4, 5, 6, 7, 0] {
                    click(18_333_024 + led * 512)?;
                    click(palette_id)?;
                    // BM_CLICK is synchronous: when it returns, Lexar has
                    // handled the selected LED and palette. A short yield is
                    // enough for its repaint queue; the old 45 ms delay was
                    // paid sixteen times across the confirmed two-pass write.
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }
                click(18_339_680)?;
                std::thread::sleep(std::time::Duration::from_millis(45));
                click(18_333_024)?;
                click(palette_id)?;
                std::thread::sleep(std::time::Duration::from_millis(35));
                Ok(())
            };
            program_static()?;
        } else {
            click(18_333_024)?;
            click(palette_id)?;
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(70));
    click(18_309_376)?;
    // SendMessageW waits for the vendor Apply handler itself. Keep only a
    // small guard for its asynchronous config flush before verification.
    std::thread::sleep(std::time::Duration::from_millis(220));
    unsafe { let _ = ShowWindow(window, SW_HIDE); }
    let expected = if effect == "off" { "led_sw=0" } else { "led_sw=1" };
    let committed = std::fs::read_to_string(&config).unwrap_or_default();
    if committed.lines().any(|line| line == expected)
        && (effect == "off" || ram_effect_matches(&committed, effect, color)) { Ok(()) }
    else { Err("Bridge Lexar không xác nhận đúng màu/hiệu ứng đã chọn".into()) }
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let target = to.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Provision only Lexar's signed hardware bridge in Kanali's private data
/// directory.  This deliberately does not require the Lexar desktop app to be
/// installed or left running.  The original, user-downloaded package remains
/// the source of the proprietary files; Kanali does not redistribute them.
fn ensure_lexar_bridge() -> Result<std::path::PathBuf, String> {
    let local = std::path::PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or("Không tìm thấy LOCALAPPDATA")?,
    );
    let bridge = local.join("Kanali").join("vendor").join("lexar");
    if bridge.join("Gaming.exe").is_file() && bridge.join("hid.exe").is_file() {
        return Ok(bridge);
    }

    // Development/recovery extraction created while inspecting the official
    // package.  It is also useful after the user uninstalls the desktop app.
    let extracted = std::env::temp_dir()
        .join("kanali-lexar-payload")
        .join("app");
    if extracted.join("Gaming.exe").is_file() {
        copy_tree(&extracted, &bridge)?;
    } else {
        let home = std::path::PathBuf::from(
            std::env::var_os("USERPROFILE").ok_or("Không tìm thấy USERPROFILE")?,
        );
        let package = home
            .join("Downloads")
            .join("Lexar RGB Sync for Windows.zip");
        if !package.is_file() {
            return Err(
                "Không tìm thấy gói chính hãng 'Lexar RGB Sync for Windows.zip' trong Downloads"
                    .into(),
            );
        }
        let unpack = std::env::temp_dir().join("kanali-lexar-package");
        let _ = std::fs::remove_dir_all(&unpack);
        std::fs::create_dir_all(&unpack).map_err(|e| e.to_string())?;
        let status = Command::new("tar.exe")
            .args(["-xf"])
            .arg(&package)
            .arg("-C")
            .arg(&unpack)
            .creation_flags(HIDDEN)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("Không giải nén được gói Lexar chính hãng".into());
        }
        let installer = unpack.join("Lexar RGB Sync for Windows.exe");
        let inno = Command::new("where.exe")
            .arg("innoextract.exe")
            .creation_flags(HIDDEN)
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.lines().next().map(std::path::PathBuf::from))
            .ok_or(
                "Thiếu bộ giải nén bridge; hãy giữ bản Kanali đã cài thành phần điều khiển RAM",
            )?;
        let payload = std::env::temp_dir().join("kanali-lexar-payload");
        let status = Command::new(inno)
            .args(["-e", "-d"])
            .arg(&payload)
            .arg(installer)
            .creation_flags(HIDDEN)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("Không trích xuất được bridge Lexar chính hãng".into());
        }
        copy_tree(&payload.join("app"), &bridge)?;
    }

    let aac = bridge.join("Aac").join("AacSetupAIO.exe");
    let hal = std::path::Path::new(r"C:\Program Files\ENE\Aac_ENE_DRAM_RGB_AIO\x64\AacHal_x64.dll");
    if !hal.is_file() {
        let status = Command::new(&aac)
            .args(["/install", "/quiet", "/norestart"])
            .creation_flags(HIDDEN)
            .status()
            .map_err(|e| format!("Không cài được driver ENE: {e}"))?;
        if !status.success() || !hal.is_file() {
            return Err("Driver ENE không cài được; Kanali cần chạy bằng quyền quản trị".into());
        }
    }
    Ok(bridge)
}

pub fn release() -> Result<String, String> {
    sc("start", "LConnectService")?;
    sc("start", "LConnectServiceWatcher")?;
    Ok("Đã trả quyền điều khiển cho L-Connect".into())
}

#[cfg(test)]
mod rgb_tests {
    #[test]
    #[ignore = "changes the physical Lexar DIMM lighting"]
    fn lexar_bridge_turns_off_detected_dimms() {
        super::lexar_ram_off().expect("Lexar RAM bridge failed");
    }

    #[test]
    #[ignore = "changes the physical Lexar DIMM lighting"]
    fn lexar_bridge_applies_breathing() {
        super::lexar_ram_apply("breathing", "00FF00").expect("Lexar effect failed");
    }

    #[test]
    #[ignore = "changes the physical Zotac GPU lighting"]
    fn zotac_bridge_applies_static() {
        super::gpu_apply("static", "22D3EE", 50, 100).expect("Zotac effect failed");
    }

    #[test]
    #[ignore = "changes both physical lighting controllers"]
    fn synchronized_command_applies_to_ram_and_gpu() {
        super::apply_lighting("lighting|all|cycle|00FFFF|65|80")
            .expect("RAM + GPU sync effect failed");
    }

    #[test]
    #[ignore = "changes all physical lighting controllers"]
    fn synchronized_command_applies_to_every_controller() {
        super::apply_lighting("lighting|everything|breathing_rainbow|00FFFF|65|80")
            .expect("full-system sync effect failed");
    }

    #[test]
    fn parses_confirmed_ram_effect() {
        let sample = "EffectInfo0=0200000001000000080000000000000000FF000000FF000000FF000000FF000000FF000000FF000000FF000000FF00000000000000000000F8";
        assert!(super::ram_effect_matches(sample, "breathing", "00FF00"));
        assert!(!super::ram_effect_matches(sample, "static", "00FF00"));
        assert!(!super::ram_effect_matches(sample, "breathing", "FF0000"));
    }

}
