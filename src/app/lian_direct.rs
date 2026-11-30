//! Direct WinUSB backend for the Lian Li L-Wireless transmitter.
//!
//! This intentionally does not load or start L-Connect.  The packet layout is
//! the native SLV3 RF protocol used by the 0416:8040 transmitter; only lighting
//! packets are emitted, never fan/PWM packets.

use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
            },
            Usb::{WinUsb_Free, WinUsb_Initialize, WinUsb_WritePipe, WINUSB_INTERFACE_HANDLE},
        },
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ,
            FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
    },
};

const LIAN_INTERFACE: GUID = GUID::from_u128(0x1d4b2365_4749_48ea_b38a_7c6fdddd7e26);
const TX_VID_PID: &str = "vid_0416&pid_8040";
const MASTER: [u8; 6] = [0x09, 0x1f, 0x87, 0xe5, 0x66, 0xe4];
const CHANNEL: u8 = 8;

#[derive(Clone, Copy)]
struct Group {
    mac: [u8; 6],
    rx: u8,
    leds: u8,
    fan: bool,
}

const GROUPS: [Group; 5] = [
    Group {
        mac: [0x20, 0x5c, 0x22, 0x72, 0xab, 0x3c],
        rx: 1,
        leds: 132,
        fan: false,
    },
    Group {
        mac: [0x12, 0x70, 0xc2, 0x88, 0x19, 0x70],
        rx: 2,
        leds: 116,
        fan: false,
    },
    Group {
        mac: [0xde, 0x6b, 0x7f, 0x72, 0xab, 0x3c],
        rx: 3,
        leds: 52,
        fan: true,
    },
    Group {
        mac: [0xb3, 0x7d, 0x21, 0x72, 0xab, 0x3c],
        rx: 4,
        leds: 78,
        fan: true,
    },
    Group {
        mac: [0x03, 0x23, 0x34, 0x72, 0xab, 0x3c],
        rx: 5,
        leds: 78,
        fan: true,
    },
];

struct Tx {
    file: HANDLE,
    usb: WINUSB_INTERFACE_HANDLE,
}

impl Drop for Tx {
    fn drop(&mut self) {
        unsafe {
            let _ = WinUsb_Free(self.usb);
            let _ = CloseHandle(self.file);
        }
    }
}

fn interface_path(vid_pid: &str) -> Result<String, String> {
    unsafe {
        let mut len = 0u32;
        let r = CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &LIAN_INTERFACE,
            PCWSTR::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if r != CR_SUCCESS {
            return Err(format!("Không liệt kê được L-Wireless ({})", r.0));
        }
        let mut buf = vec![0u16; len as usize];
        let r = CM_Get_Device_Interface_ListW(
            &LIAN_INTERFACE,
            PCWSTR::null(),
            &mut buf,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if r != CR_SUCCESS {
            return Err(format!("Không đọc được L-Wireless ({})", r.0));
        }
        buf.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .find(|p| p.to_ascii_lowercase().contains(vid_pid))
            .ok_or_else(|| format!("Không tìm thấy thiết bị L-Wireless {vid_pid}"))
    }
}

fn open_usb(vid_pid: &str) -> Result<Tx, String> {
    let path: Vec<u16> = interface_path(vid_pid)?
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let file = CreateFileW(
            PCWSTR(path.as_ptr()),
            FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
            HANDLE::default(),
        )
        .map_err(|e| format!("Không mở được SLV3TX: {e}"))?;
        let mut usb = WINUSB_INTERFACE_HANDLE::default();
        if let Err(e) = WinUsb_Initialize(file, &mut usb) {
            let _ = CloseHandle(file);
            return Err(format!("Không khởi tạo được WinUSB L-Wireless: {e}"));
        }
        Ok(Tx { file, usb })
    }
}

fn open_tx() -> Result<Tx, String> {
    open_usb(TX_VID_PID)
}

impl Tx {
    fn write(&self, packet: &[u8; 64]) -> Result<(), String> {
        let mut written = 0u32;
        unsafe { WinUsb_WritePipe(self.usb, 0x01, packet, Some(&mut written), None) }
            .map_err(|e| format!("L-Wireless từ chối gói USB: {e}"))?;
        if written != 64 {
            return Err(format!("Gói USB thiếu: {written}/64 byte"));
        }
        Ok(())
    }

    fn rf(&self, rx: u8, data: &[u8; 240]) -> Result<(), String> {
        for page in 0..4u8 {
            let mut packet = [0u8; 64];
            packet[0] = 16;
            packet[1] = page;
            packet[2] = CHANNEL;
            packet[3] = rx;
            packet[4..].copy_from_slice(&data[page as usize * 60..page as usize * 60 + 60]);
            self.write(&packet)?;
        }
        Ok(())
    }
}

const CHUNK: usize = 220;
const MAX_COMPRESSED: usize = 12_288;
static EFFECT_SEQUENCE: AtomicU32 = AtomicU32::new(1);

struct Upload {
    group: Group,
    compressed: Vec<u8>,
    frames: u16,
    interval_ticks: u16,
    id: [u8; 4],
}

impl Upload {
    fn packet(&self, index: usize) -> [u8; 240] {
        let total = self.compressed.len().div_ceil(CHUNK) + 1;
        let mut packet = [0u8; 240];
        packet[0] = 18;
        packet[1] = 32;
        packet[2..8].copy_from_slice(&self.group.mac);
        packet[8..14].copy_from_slice(&MASTER);
        packet[14..18].copy_from_slice(&self.id);
        packet[18] = index as u8;
        packet[19] = total as u8;
        if index == 0 {
            packet[20..24].copy_from_slice(&(self.compressed.len() as u32).to_be_bytes());
            packet[25..27].copy_from_slice(&self.frames.to_be_bytes());
            packet[27] = self.group.leds;
            packet[32..34].copy_from_slice(&self.interval_ticks.to_be_bytes());
        } else {
            let offset = (index - 1) * CHUNK;
            let data = &self.compressed[offset..self.compressed.len().min(offset + CHUNK)];
            packet[20..20 + data.len()].copy_from_slice(data);
        }
        packet
    }

    fn packet_count(&self) -> usize {
        self.compressed.len().div_ceil(CHUNK) + 1
    }
}

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}

fn scale(rgb: [u8; 3], level: f32) -> [u8; 3] {
    [
        (rgb[0] as f32 * level).round() as u8,
        (rgb[1] as f32 * level).round() as u8,
        (rgb[2] as f32 * level).round() as u8,
    ]
}

fn render(
    effect: &str,
    leds: u8,
    color: [u8; 3],
    speed: u8,
    brightness: u8,
) -> Result<(Vec<u8>, u16, u16), String> {
    let frame_count = match effect {
        "static" | "off" => 1usize,
        "breathing" | "breathing_rainbow" => 32,
        "rainbow" | "comet_rainbow" | "cycle" | "wave" | "comet" => 36,
        "strobe" => 12,
        _ => return Err("Hiệu ứng L-Wireless không hợp lệ".into()),
    };
    // The UI speed represents one complete animation cycle, not a native
    // controller value. Use the same 8.0 s -> 0.8 s curve as the ENE and
    // Zotac adapters, then derive L-Wireless' per-frame interval from it.
    // This also keeps different Lian effects at the same perceived speed.
    let normalized = (speed.clamp(1, 100) - 1) as f32 / 99.0;
    let period_ms = 8000.0 * (800.0_f32 / 8000.0).powf(normalized);
    let interval_ticks = (period_ms / frame_count as f32)
        .round()
        .clamp(12.0, u16::MAX as f32) as u16;
    let brightness = brightness.min(100) as f32 / 100.0;
    let color = scale(color, brightness);
    let mut raw = Vec::with_capacity(frame_count * leds as usize * 3);
    for frame in 0..frame_count {
        let phase = frame as f32 / frame_count as f32;
        for led in 0..leds as usize {
            let position = led as f32 / leds as f32;
            let rgb = match effect {
                "static" => color,
                "off" => [0, 0, 0],
                "breathing" => scale(color, 0.04 + 0.96 * (0.5 - 0.5 * (phase * TAU).cos())),
                "breathing_rainbow" => scale(
                    hsv(position + phase, 1.0, 1.0),
                    brightness * (0.04 + 0.96 * (0.5 - 0.5 * (phase * TAU).cos())),
                ),
                "rainbow" => scale(hsv(position + phase, 1.0, 1.0), brightness),
                "comet_rainbow" => {
                    let distance = (position - phase).rem_euclid(1.0);
                    scale(
                        hsv(position + phase, 1.0, 1.0),
                        brightness
                            * if distance < 0.22 {
                                (1.0 - distance / 0.22).powf(1.7)
                            } else {
                                0.015
                            },
                    )
                }
                "cycle" => scale(hsv(phase, 1.0, 1.0), brightness),
                "wave" => scale(
                    color,
                    0.06 + 0.94 * (0.5 + 0.5 * ((position * 3.0 - phase) * TAU).cos()),
                ),
                "comet" => {
                    let distance = (position - phase).rem_euclid(1.0);
                    scale(
                        color,
                        if distance < 0.22 {
                            (1.0 - distance / 0.22).powf(1.7)
                        } else {
                            0.015
                        },
                    )
                }
                "strobe" => scale(color, if frame % 4 == 0 { 1.0 } else { 0.0 }),
                _ => unreachable!(),
            };
            raw.extend_from_slice(&rgb);
        }
    }
    let compressed = crate::tinyuz::compress(&raw)?;
    if compressed.len() > MAX_COMPRESSED {
        return Err(format!("Hiệu ứng nén quá lớn: {} byte", compressed.len()));
    }
    Ok((compressed, frame_count as u16, interval_ticks))
}

fn effect_id(compressed: &[u8], frames: u16, leds: u8, interval: u16) -> [u8; 4] {
    let mut hash = 0x811c_9dc5u32;
    for byte in compressed
        .iter()
        .copied()
        .chain(frames.to_be_bytes())
        .chain([leds])
        .chain(interval.to_be_bytes())
    {
        hash = (hash ^ byte as u32).wrapping_mul(0x0100_0193);
    }
    let mut id = hash.to_be_bytes();
    id[0] |= 0x80;
    id
}

fn next_nonce() -> u32 {
    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    clock ^ EFFECT_SEQUENCE.fetch_add(1, Ordering::Relaxed)
}

fn prepare(
    group: Group,
    effect: &str,
    rgb: [u8; 3],
    speed: u8,
    brightness: u8,
    nonce: u32,
) -> Result<Upload, String> {
    let (compressed, frames, interval_ticks) = render(effect, group.leds, rgb, speed, brightness)?;
    let hash = u32::from_be_bytes(effect_id(&compressed, frames, group.leds, interval_ticks));
    let mut id = (hash ^ nonce).to_be_bytes();
    id[0] |= 0x80;
    Ok(Upload {
        group,
        compressed,
        frames,
        interval_ticks,
        id,
    })
}

fn send_uploads(tx: &Tx, uploads: &[Upload]) -> Result<(), String> {
    // Send metadata to every receiver in the same round. This keeps the old
    // four-copy reliability requirement without delaying each group behind
    // all previous groups.
    for round in 0..4 {
        for upload in uploads {
            tx.rf(upload.group.rx, &upload.packet(0))?;
        }
        if round != 3 {
            thread::sleep(Duration::from_millis(20));
        }
    }
    // Stage every receiver up to (but excluding) its final payload packet.
    // Compressed sizes differ significantly between a 52-LED fan group and a
    // 132-LED Strimer. Letting a short upload finish while a long one is still
    // in flight starts their animations at different phases and can leave a
    // receiver displaying its previous frame.
    let count = uploads.iter().map(Upload::packet_count).max().unwrap_or(1);
    for index in 1..count {
        // Duplicate data while it is still only staged. A lost RF packet can
        // then be recovered without restarting a running animation later.
        for _ in 0..2 {
            for upload in uploads {
                if index + 1 < upload.packet_count() {
                    tx.rf(upload.group.rx, &upload.packet(index))?;
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }
    // The last indexed packet is the receiver's commit point. Send all commit
    // packets as one tight burst so five independently sized devices switch on
    // the same button press and begin at the same animation frame.
    thread::sleep(Duration::from_millis(15));
    for round in 0..2 {
        for upload in uploads {
            let last = upload.packet_count() - 1;
            if last > 0 {
                tx.rf(upload.group.rx, &upload.packet(last))?;
            }
        }
        if round == 0 {
            thread::sleep(Duration::from_millis(4));
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn legacy_header(group: Group, compressed: &[u8], id: [u8; 4]) -> [u8; 240] {
    let mut header = [0u8; 240];
    header[0] = 18;
    header[1] = 32;
    header[2..8].copy_from_slice(&group.mac);
    header[8..14].copy_from_slice(&MASTER);
    header[14..18].copy_from_slice(&id);
    header[18] = 0;
    header[19] = 2;
    header[20..24].copy_from_slice(&(compressed.len() as u32).to_be_bytes());
    header[25..27].copy_from_slice(&1u16.to_be_bytes());
    header[27] = group.leds;
    let interval: u16 = if group.fan { 55 } else { 5 };
    header[32..34].copy_from_slice(&interval.to_be_bytes());

    header
}

fn save_controller_state(tx: &Tx) -> Result<(), String> {
    let mut data = [0u8; 240];
    data[0] = 18;
    data[1] = 21;
    data[2..8].fill(0xff);
    data[8..14].copy_from_slice(&MASTER);
    data[14] = 0xff;
    for _ in 0..3 {
        tx.rf(0xff, &data)?;
    }
    Ok(())
}

pub fn apply(
    target: &str,
    effect: &str,
    color: &str,
    speed: u8,
    brightness: u8,
) -> Result<String, String> {
    apply_inner(target, effect, color, speed, brightness, None)
}

pub fn apply_synchronized(
    target: &str,
    effect: &str,
    color: &str,
    speed: u8,
    brightness: u8,
    ready: &std::sync::Barrier,
) -> Result<String, String> {
    apply_inner(target, effect, color, speed, brightness, Some(ready))
}

fn apply_inner(
    target: &str,
    effect: &str,
    color: &str,
    speed: u8,
    brightness: u8,
    ready: Option<&std::sync::Barrier>,
) -> Result<String, String> {
    if !matches!(
        effect,
        "static"
            | "off"
            | "breathing"
            | "rainbow"
            | "cycle"
            | "wave"
            | "comet"
            | "strobe"
            | "breathing_rainbow"
            | "comet_rainbow"
    ) {
        return Err("Hiệu ứng L-Wireless không được hỗ trợ".into());
    }
    let n = u32::from_str_radix(color, 16).map_err(|_| "Màu RGB không hợp lệ")?;
    let rgb = if effect == "off" {
        [0, 0, 0]
    } else {
        [(n >> 16) as u8, (n >> 8) as u8, n as u8]
    };
    let tx = open_tx().or_else(|first| {
        thread::sleep(Duration::from_millis(60));
        open_tx().map_err(|_| first)
    })?;
    let groups: Vec<Group> = GROUPS
        .into_iter()
        .filter(|g| match target {
            "fans" => g.fan,
            "strimer" => !g.fan,
            "lian" => true,
            "rx1" => g.rx == 1,
            "rx2" => g.rx == 2,
            "rx3" => g.rx == 3,
            "rx4" => g.rx == 4,
            "rx5" => g.rx == 5,
            _ => false,
        })
        .collect();
    if groups.is_empty() {
        return Err("Nhóm L-Wireless không hợp lệ".into());
    }
    let nonce = next_nonce();
    let uploads = groups
        .iter()
        .copied()
        .map(|group| prepare(group, effect, rgb, speed, brightness, nonce))
        .collect::<Result<Vec<_>, _>>()?;
    // For full-system sync, stage the comparatively large wireless animation
    // first. Release RAM and GPU exactly when its first complete frame set has
    // reached every receiver instead of letting them run ahead while uploading.
    let first_upload = send_uploads(&tx, &uploads);
    if let Some(gate) = ready {
        gate.wait();
    }
    first_upload?;
    // All redundancy is sent before the commit point. Do not upload again
    // after animation start: doing so made individual receivers pause/restart
    // at 320 ms and 940 ms and looked like a frozen LED group.
    save_controller_state(&tx)?;
    Ok(format!(
        "Đã tải hiệu ứng {effect} trực tiếp vào L-Wireless · các nhóm chạy đồng bộ"
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn effects_fit_receiver_memory() {
        for leds in [52, 78, 116, 132] {
            for effect in [
                "static",
                "off",
                "breathing",
                "rainbow",
                "cycle",
                "wave",
                "comet",
                "strobe",
                "breathing_rainbow",
                "comet_rainbow",
            ] {
                let (data, frames, _) =
                    super::render(effect, leds, [0x11, 0x88, 0xee], 50, 100).unwrap();
                assert!(
                    !data.is_empty() && data.len() <= super::MAX_COMPRESSED,
                    "{effect}/{leds}: {}",
                    data.len()
                );
                assert_eq!(frames == 1, matches!(effect, "static" | "off"));
            }
        }
    }

    #[test]
    #[ignore = "changes physical L-Wireless lighting"]
    fn direct_static_red_all_groups() {
        super::apply("lian", "static", "FF0000", 50, 100).expect("direct L-Wireless failed");
    }

    #[test]
    #[ignore = "changes physical L-Wireless lighting"]
    fn direct_rainbow_all_groups() {
        super::apply("lian", "rainbow", "00FFFF", 50, 100).expect("direct rainbow failed");
    }

    #[test]
    #[ignore = "changes physical L-Wireless lighting"]
    fn direct_transition_sequence() {
        for color in ["FF0000", "00FF00", "0000FF"] {
            super::apply("lian", "static", color, 50, 100).expect("direct transition failed");
        }
    }

    #[test]
    #[ignore = "checks every paired L-Wireless receiver separately"]
    fn direct_each_paired_receiver() {
        for (target, color) in [
            ("rx1", "FF0000"),
            ("rx2", "00FF00"),
            ("rx3", "0000FF"),
            ("rx4", "FFFF00"),
            ("rx5", "00FFFF"),
        ] {
            super::apply(target, "static", color, 50, 70)
                .unwrap_or_else(|error| panic!("{target} failed: {error}"));
        }
        super::apply("lian", "cycle", "00FFFF", 60, 80).expect("failed to restore a common effect");
    }
}
