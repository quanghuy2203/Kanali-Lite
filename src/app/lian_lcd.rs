//! Native WinUSB control for the five Lian Li TL Wireless LCD modules.
//! Only display commands are sent; this module never touches fan PWM.

use cbc::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
use std::{
    io::BufReader,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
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

type DesCbc = cbc::Encryptor<des::Des>;
const USB_DEVICE_INTERFACE: GUID = GUID::from_u128(0x88bae032_5a81_49f0_bc3d_a4ff138216d6);
const VID_PID: &str = "vid_1cbe&pid_0006";
const KEY: [u8; 8] = *b"slv3tuzx";
static ANIMATION_GENERATION: AtomicU64 = AtomicU64::new(0);

pub const LCDS: [(&str, &str, u8, u8); 5] = [
    ("E12ABFBB331F0E66", "TL LCD G3 · Fan 1", 3, 1),
    ("E9624A3AB31E0366", "TL LCD G3 · Fan 2", 3, 2),
    ("123274B02A1F0D66", "TL LCD G4 · Fan 1", 4, 0),
    ("8BD8073A341E1066", "TL LCD G4 · Fan 2", 4, 1),
    ("28C23991581E01A6", "TL LCD G4 · Fan 3", 4, 2),
];

struct Lcd {
    file: HANDLE,
    usb: WINUSB_INTERFACE_HANDLE,
}

impl Drop for Lcd {
    fn drop(&mut self) {
        unsafe {
            let _ = WinUsb_Free(self.usb);
            let _ = CloseHandle(self.file);
        }
    }
}

fn paths() -> Result<Vec<String>, String> {
    unsafe {
        let mut len = 0u32;
        let result = CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &USB_DEVICE_INTERFACE,
            PCWSTR::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if result != CR_SUCCESS {
            return Err(format!("Không liệt kê được TL LCD ({})", result.0));
        }
        let mut buffer = vec![0u16; len as usize];
        let result = CM_Get_Device_Interface_ListW(
            &USB_DEVICE_INTERFACE,
            PCWSTR::null(),
            &mut buffer,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if result != CR_SUCCESS {
            return Err(format!("Không đọc được TL LCD ({})", result.0));
        }
        Ok(buffer
            .split(|&value| value == 0)
            .filter(|value| !value.is_empty())
            .map(String::from_utf16_lossy)
            .filter(|path| path.to_ascii_lowercase().contains(VID_PID))
            .collect())
    }
}

pub fn detected_serials() -> Vec<String> {
    paths()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|path| {
            let parts: Vec<_> = path.split('#').collect();
            parts.get(2).map(|serial| serial.to_ascii_uppercase())
        })
        .collect()
}

fn open(serial: &str) -> Result<Lcd, String> {
    let path = paths()?
        .into_iter()
        .find(|path| {
            path.to_ascii_uppercase()
                .contains(&serial.to_ascii_uppercase())
        })
        .ok_or_else(|| format!("Không tìm thấy LCD {serial}"))?;
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let file = CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
            HANDLE::default(),
        )
        .map_err(|error| format!("Không mở được LCD {serial}: {error}"))?;
        let mut usb = WINUSB_INTERFACE_HANDLE::default();
        if let Err(error) = WinUsb_Initialize(file, &mut usb) {
            let _ = CloseHandle(file);
            return Err(format!("Không khởi tạo được LCD {serial}: {error}"));
        }
        Ok(Lcd { file, usb })
    }
}

fn packet(command: u8, data: &[u8]) -> Result<Vec<u8>, String> {
    let mut plain = [0u8; 504];
    plain[0] = command;
    plain[2] = 26;
    plain[3] = 109;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u32;
    plain[4..8].copy_from_slice(&stamp.to_le_bytes());
    if command == 101 {
        plain[8..12].copy_from_slice(&(data.len() as u32).to_be_bytes());
    } else if let Some(&value) = data.first() {
        plain[8] = value;
    }
    let mut encrypted = vec![0u8; 512];
    encrypted[..plain.len()].copy_from_slice(&plain);
    let encrypted = DesCbc::new(&KEY.into(), &KEY.into())
        .encrypt_padded_mut::<Pkcs7>(&mut encrypted, plain.len())
        .map_err(|_| "Không mã hóa được lệnh LCD".to_string())?;
    let mut result =
        Vec::with_capacity(encrypted.len() + if command == 101 { data.len() } else { 0 });
    result.extend_from_slice(encrypted);
    if command == 101 {
        result.extend_from_slice(data);
    }
    Ok(result)
}

fn send(serial: &str, command: u8, data: &[u8]) -> Result<(), String> {
    let lcd = open(serial)?;
    send_open(&lcd, serial, command, data)
}

fn send_open(lcd: &Lcd, serial: &str, command: u8, data: &[u8]) -> Result<(), String> {
    let packet = packet(command, data)?;
    let mut written = 0u32;
    unsafe { WinUsb_WritePipe(lcd.usb, 0x01, &packet, Some(&mut written), None) }
        .map_err(|error| format!("LCD {serial} từ chối lệnh: {error}"))?;
    if written as usize != packet.len() {
        return Err(format!(
            "LCD {serial} chỉ nhận {written}/{} byte",
            packet.len()
        ));
    }
    // The vendor acknowledgement is asynchronous. Do not block while waiting
    // for it: a complete WinUSB write commits this command.
    Ok(())
}

fn targets(target: Option<&str>) -> Vec<&'static str> {
    match target {
        Some(serial) => LCDS
            .iter()
            .filter(|lcd| lcd.0 == serial)
            .map(|lcd| lcd.0)
            .collect(),
        None => LCDS.iter().map(|lcd| lcd.0).collect(),
    }
}

pub fn stop_animation() {
    ANIMATION_GENERATION.fetch_add(1, Ordering::SeqCst);
}

fn stop_lconnect() {
    const HIDDEN: u32 = 0x0800_0000;
    use std::os::windows::process::CommandExt;
    for service in ["LConnectServiceWatcher", "LConnectService"] {
        let _ = Command::new("sc.exe")
            .args(["stop", service])
            .creation_flags(HIDDEN)
            .output();
    }
}

fn jpeg(path: &Path) -> Result<Vec<u8>, String> {
    let image = image::open(path).map_err(|error| format!("Không đọc được ảnh: {error}"))?;
    let side = image.width().min(image.height());
    let x = (image.width() - side) / 2;
    let y = (image.height() - side) / 2;
    let image = image
        .crop_imm(x, y, side, side)
        .resize_exact(400, 400, image::imageops::FilterType::Lanczos3)
        .to_rgb8();
    let mut output = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 92)
        .encode_image(&image)
        .map_err(|error| format!("Không mã hóa được ảnh LCD: {error}"))?;
    Ok(output)
}

fn encode_frame(image: image::DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let side = image.width().min(image.height());
    let image = image
        .crop_imm(
            (image.width() - side) / 2,
            (image.height() - side) / 2,
            side,
            side,
        )
        .resize_exact(400, 400, image::imageops::FilterType::Lanczos3)
        .to_rgb8();
    let mut output = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, quality)
        .encode_image(&image)
        .map_err(|error| format!("Không mã hóa được khung hình LCD: {error}"))?;
    Ok(output)
}

fn open_targets(target: Option<&str>) -> Result<Vec<(&'static str, Lcd)>, String> {
    targets(target)
        .into_iter()
        .map(|serial| open(serial).map(|lcd| (serial, lcd)))
        .collect()
}

fn stream_frames(
    target: Option<String>,
    frames: Vec<Vec<u8>>,
    frame_ms: u64,
) -> Result<String, String> {
    if frames.is_empty() {
        return Err("Nội dung động không có khung hình".into());
    }
    stop_lconnect();
    let generation = ANIMATION_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let target_name = target.clone();
    std::thread::spawn(move || {
        let Ok(devices) = open_targets(target.as_deref()) else {
            return;
        };
        let mut index = 0usize;
        while ANIMATION_GENERATION.load(Ordering::SeqCst) == generation {
            let started = std::time::Instant::now();
            for (serial, lcd) in &devices {
                if ANIMATION_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                let _ = send_open(lcd, serial, 101, &frames[index]);
            }
            index = (index + 1) % frames.len();
            std::thread::sleep(Duration::from_millis(frame_ms).saturating_sub(started.elapsed()));
        }
    });
    Ok(format!(
        "Đang phát động trên {}",
        target_name.as_deref().unwrap_or("cả 5 LCD")
    ))
}

pub fn play_gif(target: Option<String>, path: PathBuf, speed: u8) -> Result<String, String> {
    use image::AnimationDecoder;
    let file = std::fs::File::open(&path).map_err(|error| format!("Không mở được GIF: {error}"))?;
    let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file))
        .map_err(|error| format!("GIF không hợp lệ: {error}"))?;
    let decoded = decoder
        .into_frames()
        .collect_frames()
        .map_err(|error| format!("Không giải mã được GIF: {error}"))?;
    let mut frames = Vec::new();
    for frame in decoded.into_iter().take(180) {
        frames.push(encode_frame(
            image::DynamicImage::ImageRgba8(frame.into_buffer()),
            82,
        )?);
    }
    let frame_ms = 180u64
        .saturating_sub(speed.clamp(1, 100) as u64 * 14 / 10)
        .max(40);
    stream_frames(target, frames, frame_ms)
}

fn effect_frame(effect: &str, phase: f32) -> image::DynamicImage {
    let image = image::RgbImage::from_fn(400, 400, |x, y| {
        let fx = x as f32 - 200.0;
        let fy = y as f32 - 200.0;
        let distance = (fx * fx + fy * fy).sqrt();
        let angle = fy.atan2(fx);
        let hue = match effect {
            "Neon Orbit" => (angle / std::f32::consts::TAU + phase + distance / 700.0).fract(),
            "Pulse Rings" => (distance / 115.0 - phase * 1.8).fract(),
            "Aurora" => ((x as f32 / 400.0) + (y as f32 / 400.0).sin() * 0.16 + phase).fract(),
            "Cyber Grid" => (((x / 28 + y / 28) as f32 * 0.08) + phase).fract(),
            _ => ((angle / std::f32::consts::TAU) + phase).fract(),
        };
        let wave = match effect {
            "Pulse Rings" => ((distance / 16.0 - phase * 18.0).sin() * 0.5 + 0.5).powf(3.0),
            "Cyber Grid" => {
                if x % 40 < 3 || y % 40 < 3 {
                    0.95
                } else {
                    0.12
                }
            }
            _ => 0.42 + 0.58 * ((distance / 42.0 - phase * 8.0).sin() * 0.5 + 0.5),
        };
        let h = hue * 6.0;
        let c = (wave * 255.0) as u8;
        let q = ((1.0 - (h % 2.0 - 1.0).abs()) * wave * 255.0) as u8;
        match h as u8 % 6 {
            0 => image::Rgb([c, q, 20]),
            1 => image::Rgb([q, c, 20]),
            2 => image::Rgb([20, c, q]),
            3 => image::Rgb([20, q, c]),
            4 => image::Rgb([q, 20, c]),
            _ => image::Rgb([c, 20, q]),
        }
    });
    image::DynamicImage::ImageRgb8(image)
}

pub fn play_effect(target: Option<String>, effect: String, speed: u8) -> Result<String, String> {
    let frame_count = 30usize;
    let mut frames = Vec::with_capacity(frame_count);
    for index in 0..frame_count {
        frames.push(encode_frame(
            effect_frame(&effect, index as f32 / frame_count as f32),
            80,
        )?);
    }
    let frame_ms = 220u64
        .saturating_sub(speed.clamp(1, 100) as u64 * 17 / 10)
        .max(45);
    stream_frames(target, frames, frame_ms)
}

pub fn apply_image(target: Option<&str>, path: &Path) -> Result<String, String> {
    stop_animation();
    stop_lconnect();
    let image = jpeg(path)?;
    let serials: Vec<&str> = match target {
        Some(serial) => vec![serial],
        None => LCDS.iter().map(|lcd| lcd.0).collect(),
    };
    let mut errors = Vec::new();
    let mut applied = 0;
    for serial in serials {
        match send(serial, 101, &image) {
            Ok(()) => applied += 1,
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(format!("Đã cập nhật ảnh cho {applied} màn hình TL LCD"))
    } else {
        Err(errors.join("; "))
    }
}

pub fn configure(target: Option<&str>, brightness: u8, rotation: u8) -> Result<String, String> {
    stop_lconnect();
    let serials: Vec<&str> = match target {
        Some(serial) => vec![serial],
        None => LCDS.iter().map(|lcd| lcd.0).collect(),
    };
    let mut errors = Vec::new();
    for serial in serials.iter().copied() {
        if let Err(error) = send(serial, 14, &[brightness.min(100)]) {
            errors.push(error);
            continue;
        }
        if let Err(error) = send(serial, 13, &[rotation.min(3)]) {
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(format!(
            "Đã áp dụng thiết lập cho {} màn hình TL LCD",
            serials.len()
        ))
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn image_packet_uses_vendor_header_and_payload() {
        let payload = vec![0xff; 1234];
        let packet = super::packet(101, &payload).unwrap();
        assert_eq!(packet.len(), 512 + payload.len());
        assert_eq!(&packet[512..], payload.as_slice());
    }

    #[test]
    #[ignore = "requires connected TL LCD hardware"]
    fn finds_connected_lcds() {
        let serials = super::detected_serials();
        println!("TL LCD: {serials:?}");
        assert!(!serials.is_empty());
    }

    #[test]
    #[ignore = "changes connected TL LCD hardware"]
    fn configures_first_lcd() {
        let result = super::configure(Some(super::LCDS[0].0), 100, 0).unwrap();
        println!("{result}");
    }

    #[test]
    #[ignore = "changes connected TL LCD hardware"]
    fn shows_test_pattern_on_first_lcd() {
        let image = image::RgbImage::from_fn(400, 400, |x, y| {
            let dx = x as f32 - 200.0;
            let dy = y as f32 - 200.0;
            let ring = ((dx * dx + dy * dy).sqrt() as u32 / 22) % 2;
            if ring == 0 {
                image::Rgb([215, 255, 58])
            } else {
                image::Rgb([13, 18, 26])
            }
        });
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92)
            .encode_image(&image)
            .unwrap();
        super::stop_lconnect();
        super::send(super::LCDS[0].0, 101, &jpeg).unwrap();
    }

    #[test]
    #[ignore = "animates connected TL LCD hardware"]
    fn animates_first_lcd() {
        super::play_effect(
            Some(super::LCDS[0].0.to_owned()),
            "Neon Orbit".to_owned(),
            70,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));
        super::stop_animation();
    }
}
