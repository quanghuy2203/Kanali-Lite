//! Lightweight host telemetry and opt-in RGB ownership helpers.
use kanali_rs::config::{LightingInfo, Telemetry};
use serde::Deserialize;
use serde_json::json;
use std::{os::windows::process::CommandExt, process::Command, time::{Duration, Instant}};
use windows::Win32::{
    Foundation::FILETIME,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};
use wmi::{COMLibrary, WMIConnection};

const HIDDEN: u32 = 0x0800_0000;
const OPENRGB: &str = r"C:\Program Files\Lian-Li\L-Connect 3\OpenRGB\OpenRGB.exe";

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
        openrgb_available: std::path::Path::new(OPENRGB).is_file(),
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
                info.lian_wireless = rows.into_iter().filter_map(|r| r.device_id).any(|id| {
                    id.to_ascii_uppercase().contains("VID_0416&PID_8040")
                });
            }
        }
    }
    info.message = if info.lconnect_running {
        "L-Connect đang giữ quyền điều khiển RGB"
    } else if info.openrgb_available {
        "Sẵn sàng điều khiển độc quyền"
    } else {
        "Không tìm thấy bộ điều khiển OpenRGB"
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
    let _ = Command::new("taskkill.exe")
        .args(["/IM", "OpenRGB.exe", "/F"])
        .creation_flags(HIDDEN)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(700));

    // Never issue a global OpenRGB command: L-Connect exposes fan controllers
    // too. Select only the Zotac controller, then immediately return fan control.
    let mut child = Command::new(OPENRGB)
        .args([
            "--noautoconnect",
            "--device",
            "ZOTAC",
            "--color",
            "000000",
            "--brightness",
            "0",
        ])
        .creation_flags(HIDDEN)
        .spawn()
        .map_err(|e| format!("Không mở được OpenRGB: {e}"))?;
    let mut gpu_ok = false;
    for _ in 0..40 {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            gpu_ok = status.success();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = child.kill();

    // Apply the DIMM command while L-Connect/OpenRGB remain stopped.
    let ram = lexar_ram_off();

    match (gpu_ok, ram) {
        (true, Ok(())) => Ok(
            "Đã tắt LED Zotac GPU và RAM Lexar; L-Connect vẫn được giữ ở trạng thái tắt".into(),
        ),
        (true, Err(e)) => Err(format!("GPU đã tắt, RAM Lexar chưa tắt: {e}")),
        (false, Ok(())) => Err("RAM đã nhận lệnh, nhưng OpenRGB không tìm thấy Zotac GPU".into()),
        (false, Err(e)) => Err(format!("Không tắt được GPU hoặc RAM: {e}")),
    }
}

fn stop_lconnect() -> Result<(), String> {
    if service_running("LConnectServiceWatcher") { sc("stop", "LConnectServiceWatcher")?; }
    if service_running("LConnectService") { sc("stop", "LConnectService")?; }
    let _ = Command::new("taskkill.exe").args(["/IM", "L-Connect 3.exe", "/F"])
        .creation_flags(HIDDEN).output();
    Ok(())
}

fn gpu_apply(effect: &str, color: &str) -> Result<(), String> {
    if !std::path::Path::new(OPENRGB).is_file() { return Err("Không tìm thấy OpenRGB của L-Connect".into()); }
    let (mode, shade) = match effect {
        "off" => ("Static", "000000"),
        "breathing" => ("Breath", color),
        // Fade is a full-spectrum color transition. Zotac's Rainbow moves
        // colors between zones and becomes a rapid flash on this one-zone GPU.
        "rainbow" => ("Fade", color),
        _ => ("Static", color),
    };
    // Keep one OpenRGB SDK server alive. A short-lived client can then update
    // the GPU without performing a fresh hardware/SMBus scan on every click.
    if std::net::TcpStream::connect_timeout(
        &"127.0.0.1:6742".parse().unwrap(),
        std::time::Duration::from_millis(80),
    ).is_err() {
        Command::new(OPENRGB)
            .args(["--server", "--server-host", "127.0.0.1", "--server-port", "6742", "--noautoconnect"])
            .creation_flags(HIDDEN)
            .spawn()
            .map_err(|e| format!("Không khởi động được OpenRGB bridge: {e}"))?;
        let started = std::time::Instant::now();
        while std::net::TcpStream::connect("127.0.0.1:6742").is_err() {
            if started.elapsed() > std::time::Duration::from_secs(8) {
                return Err("OpenRGB bridge khởi động quá lâu".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(75));
        }
    }
    let status = Command::new(OPENRGB).args([
        "--client", "127.0.0.1:6742", "--device", "ZOTAC", "--mode", mode,
        "--color", shade, "--brightness", if effect == "off" { "0" } else { "100" },
        "--speed", "20",
    ]).creation_flags(HIDDEN).status().map_err(|e| format!("Không mở được OpenRGB: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("Zotac GPU không hỗ trợ chế độ {mode}")) }
}

pub fn apply_lighting(action: &str) -> Result<String, String> {
    let fields: Vec<&str> = action.split('|').collect();
    if fields.len() != 4 || fields[0] != "lighting" { return Err("Lệnh ánh sáng không hợp lệ".into()); }
    let (target, effect, color) = (fields[1], fields[2], fields[3]);
    if !matches!(effect, "off" | "static" | "breathing" | "rainbow")
        || color.len() != 6 || !color.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Hiệu ứng hoặc màu không hợp lệ".into());
    }
    if matches!(target, "fans" | "strimer" | "lian") {
        return lian_apply(target, effect, color);
    }
    stop_lconnect()?;
    match target {
        "ram" => ram_apply(effect, color)?,
        "gpu" => gpu_apply(effect, color)?,
        "all" => {
            // Always address both controllers. A delayed Lexar confirmation
            // must not prevent the independent Zotac/OpenRGB command.
            // Keep SMBus writers serialized. The persistent OpenRGB server
            // makes the GPU phase quick without racing Lexar for the bus.
            let ram = ram_apply(effect, color);
            let gpu = gpu_apply(effect, color);
            match (ram, gpu) {
                (Ok(()), Ok(())) => (),
                (Err(ram), Ok(())) => return Err(format!("GPU đã nhận lệnh; RAM: {ram}")),
                (Ok(()), Err(gpu)) => return Err(format!("RAM đã nhận lệnh; GPU: {gpu}")),
                (Err(ram), Err(gpu)) => return Err(format!("RAM: {ram}; GPU: {gpu}")),
            }
        }
        _ => return Err("Thiết bị ánh sáng không hợp lệ".into()),
    }
    let label = match effect { "off" => "Tắt", "breathing" => "Nhịp thở", "rainbow" => "Cầu vồng", _ => "Tĩnh" };
    Ok(format!("Đã áp dụng {label} cho {} · L-Connect vẫn tắt", match target { "ram" => "RAM", "gpu" => "GPU", _ => "RAM + GPU" }))
}

fn rgb_json(color: &str) -> serde_json::Value {
    let n = u32::from_str_radix(color, 16).unwrap_or(0);
    let (r, g, b) = ((n >> 16) as u8, (n >> 8) as u8, n as u8);
    json!({"ColorContext":null,"A":255,"R":r,"G":g,"B":b,
        "ScA":1.0,"ScR":r as f32 / 255.0,"ScG":g as f32 / 255.0,"ScB":b as f32 / 255.0})
}

fn ensure_lconnect_service() -> Result<(), String> {
    let freshly_started = !service_running("LConnectService");
    if freshly_started { sc("start", "LConnectService")?; }
    let started = Instant::now();
    while std::net::TcpStream::connect_timeout(
        &"127.0.0.1:11021".parse().unwrap(), Duration::from_millis(120)).is_err()
    {
        if started.elapsed() > Duration::from_secs(10) {
            return Err("Dịch vụ Lian Li khởi động quá lâu".into());
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    // Request type 1 deliberately returns an empty HTTP body in current
    // L-Connect builds, so the old JSON/MacStr readiness check could never
    // succeed. The RF controller is initialized about 5 seconds after a cold
    // service start; an already-running service can accept writes at once.
    if freshly_started { std::thread::sleep(Duration::from_millis(6200)); }
    Ok(())
}

fn lian_post(request_type: u8, body: serde_json::Value) -> Result<(), String> {
    let url = format!("http://127.0.0.1:11021/?action=LWireless&type={request_type}");
    let response = ureq::post(&url).timeout(Duration::from_secs(5)).send_json(body)
        .map_err(|e| format!("L-Wireless không nhận lệnh: {e}"))?;
    let answer = response.into_string().unwrap_or_default();
    if answer.trim().eq_ignore_ascii_case("false") {
        Err("Controller L-Wireless đã từ chối lệnh ánh sáng".into())
    } else {
        Ok(())
    }
}

fn fan_body(effect: &str, color: &str, mac: Option<&str>, fan_count: u8, led_num: u16) -> serde_json::Value {
    let (mode, brightness, shade) = match effect {
        "off" => (3, 0, "000000"),
        "breathing" => (4, 255, color),
        "rainbow" => (1, 255, color),
        _ => (3, 255, color),
    };
    json!({"DevType":28,"MacStr":mac,"FanCount":fan_count,"SLV3Mode":4,"SLV4Mode":1,
        "TLV2Mode":mode,"SLINFWMode":0,"CLMode":1,"H2Mode":1,"P28Mode":1,
        "LC217Mode":0,"UpDownSwap":false,"MergeMode":false,
        "LC217Effects":0,"Scope":5,"Speed":5,"Direction":0,"Brightness":brightness,
        "Color":[rgb_json(shade)],"LedNum":led_num})
}

fn strimer_body(effect: &str, color: &str, mac: Option<&str>, led_num: u16) -> serde_json::Value {
    let (mode, brightness, shade) = match effect {
        "off" => (35, 0, "000000"),
        "breathing" => (32, 255, color),
        "rainbow" => (29, 255, color),
        _ => (31, 255, color),
    };
    json!({"MacStr":mac,"Mode":mode,"Scope":2,"Speed":5,"Direction":0,
        "Brightness":brightness,"Color":[rgb_json(shade)],"LedNum":led_num})
}

fn lian_apply(target: &str, effect: &str, color: &str) -> Result<String, String> {
    // The watcher automatically revives LConnectService after the user closes
    // L-Connect. Stop it first so the temporary lighting bridge can release
    // WinUSB deterministically after this command.
    if service_running("LConnectServiceWatcher") {
        sc("stop", "LConnectServiceWatcher")?;
    }
    ensure_lconnect_service()?;
    let result = (|| {
        // Address every bound group directly. The SetAll handlers (27/28)
        // depend on UI-owned snapshots and silently no-op when L-Connect's UI
        // is closed, even though they return HTTP 200.
        if matches!(target, "fans" | "lian") {
            for (mac, count, leds) in [
                ("de:6b:7f:72:ab:3c", 2, 52),
                ("b3:7d:21:72:ab:3c", 3, 78),
                ("03:23:34:72:ab:3c", 3, 78),
            ] {
                lian_post(7, fan_body(effect, color, Some(mac), count, leds))?;
            }
        }
        if matches!(target, "strimer" | "lian") {
            for (mac, leds) in [
                ("20:5c:22:72:ab:3c", 132),
                ("12:70:c2:88:19:70", 116),
            ] {
                lian_post(9, strimer_body(effect, color, Some(mac), leds))?;
            }
        }
        Ok::<_, String>(())
    })();
    // RF writes finish after the HTTP handler schedules the hardware packet.
    // Releasing WinUSB immediately was the reason v0.2.55's color test was a
    // no-op even though its HTTP request returned 200.
    if result.is_ok() { std::thread::sleep(Duration::from_millis(900)); }
    // Keep L-Connect's UI and watcher closed. The wireless controllers retain
    // their hardware effect after the service releases the USB transmitter.
    let _ = sc("stop", "LConnectService");
    let _ = sc("stop", "LConnectServiceWatcher");
    result?;
    let label = match effect { "off" => "Tắt", "breathing" => "Nhịp thở", "rainbow" => "Cầu vồng", _ => "Tĩnh" };
    Ok(format!("Đã áp dụng {label} cho {} · không thay đổi PWM", match target {
        "fans" => "3 nhóm quạt TL V2", "strimer" => "2 Strimer", _ => "quạt + Strimer"
    }))
}

fn lexar_ram_off() -> Result<(), String> {
    ram_apply("off", "FF0000")
}

const ENE_HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kanali-ene-helper.exe"));

fn ram_apply(effect: &str, color: &str) -> Result<(), String> {
    // The embedded 32-bit helper talks to the signed ENE SMBus driver used by
    // these DIMMs. Keep the known-good Lexar UI bridge as an automatic fallback
    // for development builds or if hardware verification ever fails.
    match ene_ram_apply(effect, color) {
        Ok(()) => Ok(()),
        Err(direct) => lexar_ram_apply_confirmed(effect, color)
            .map_err(|legacy| format!("ENE trực tiếp: {direct}; Lexar fallback: {legacy}")),
    }
}

fn ene_ram_apply(effect: &str, color: &str) -> Result<(), String> {
    use std::io::Write;
    if ENE_HELPER.is_empty() { return Err("bản build không chứa ENE helper".into()); }
    let dll = std::path::Path::new(r"C:\Program Files\ENE\Aac_ENE_DRAM_RGB_AIO\x86\MsIo32_ENE.dll");
    if !dll.is_file() { return Err("không tìm thấy driver ENE chính hãng".into()); }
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
    let output = Command::new(&helper).arg(effect).arg(color).arg(dll)
        .creation_flags(HIDDEN).output().map_err(|e| e.to_string())?;
    if output.status.success() { Ok(()) } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string().if_empty("ENE helper không xác nhận lệnh"))
    }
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
        super::gpu_apply("static", "22D3EE").expect("Zotac effect failed");
    }

    #[test]
    #[ignore = "changes both physical lighting controllers"]
    fn synchronized_command_applies_to_ram_and_gpu() {
        super::lexar_ram_apply_confirmed("static", "00FFFF").expect("RAM sync effect failed");
        super::gpu_apply("static", "00FFFF").expect("GPU sync effect failed");
    }

    #[test]
    fn parses_confirmed_ram_effect() {
        let sample = "EffectInfo0=0200000001000000080000000000000000FF000000FF000000FF000000FF000000FF000000FF000000FF000000FF00000000000000000000F8";
        assert!(super::ram_effect_matches(sample, "breathing", "00FF00"));
        assert!(!super::ram_effect_matches(sample, "static", "00FF00"));
        assert!(!super::ram_effect_matches(sample, "breathing", "FF0000"));
    }

    #[test]
    fn lian_payloads_are_lighting_only() {
        let fan = super::fan_body("static", "00FFFF", None, 0, 0);
        assert_eq!(fan["DevType"], 28);
        assert_eq!(fan["TLV2Mode"], 3);
        assert_eq!(fan["Color"][0]["G"], 255);
        assert!(fan.get("PWM").is_none());
        assert!(fan.get("FanSpeed").is_none());

        let strimer = super::strimer_body("rainbow", "FF0000", None, 0);
        assert_eq!(strimer["Mode"], 29);
        assert!(strimer.get("PWM").is_none());
    }
}
