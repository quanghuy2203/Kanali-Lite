//! Direct WinUSB backend for the Lian Li L-Wireless transmitter.
//!
//! This intentionally does not load or start L-Connect.  The packet layout is
//! the native SLV3 RF protocol used by the 0416:8040 transmitter; only lighting
//! packets are emitted, never fan/PWM packets.

use std::{thread, time::{Duration, SystemTime, UNIX_EPOCH}};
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
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
            FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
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
    Group { mac: [0x20,0x5c,0x22,0x72,0xab,0x3c], rx: 1, leds: 132, fan: false },
    Group { mac: [0x12,0x70,0xc2,0x88,0x19,0x70], rx: 2, leds: 116, fan: false },
    Group { mac: [0xde,0x6b,0x7f,0x72,0xab,0x3c], rx: 3, leds: 52, fan: true },
    Group { mac: [0xb3,0x7d,0x21,0x72,0xab,0x3c], rx: 4, leds: 78, fan: true },
    Group { mac: [0x03,0x23,0x34,0x72,0xab,0x3c], rx: 5, leds: 78, fan: true },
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

fn interface_path() -> Result<String, String> {
    unsafe {
        let mut len = 0u32;
        let r = CM_Get_Device_Interface_List_SizeW(
            &mut len, &LIAN_INTERFACE, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if r != CR_SUCCESS { return Err(format!("Không liệt kê được L-Wireless ({})", r.0)); }
        let mut buf = vec![0u16; len as usize];
        let r = CM_Get_Device_Interface_ListW(
            &LIAN_INTERFACE, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        if r != CR_SUCCESS { return Err(format!("Không đọc được L-Wireless ({})", r.0)); }
        buf.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .find(|p| p.to_ascii_lowercase().contains(TX_VID_PID))
            .ok_or_else(|| "Không tìm thấy bộ phát SLV3TX_V1.6".into())
    }
}

fn open_tx() -> Result<Tx, String> {
    let path: Vec<u16> = interface_path()?.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let file = CreateFileW(
            PCWSTR(path.as_ptr()), FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
            HANDLE::default(),
        ).map_err(|e| format!("Không mở được SLV3TX: {e}"))?;
        let mut usb = WINUSB_INTERFACE_HANDLE::default();
        if let Err(e) = WinUsb_Initialize(file, &mut usb) {
            let _ = CloseHandle(file);
            return Err(format!("Không khởi tạo được WinUSB L-Wireless: {e}"));
        }
        Ok(Tx { file, usb })
    }
}

impl Tx {
    fn write(&self, packet: &[u8; 64]) -> Result<(), String> {
        let mut written = 0u32;
        unsafe { WinUsb_WritePipe(self.usb, 0x01, packet, Some(&mut written), None) }
            .map_err(|e| format!("L-Wireless từ chối gói USB: {e}"))?;
        if written != 64 { return Err(format!("Gói USB thiếu: {written}/64 byte")); }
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

fn effect_id() -> [u8; 4] {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let day_ms = (ms % 86_400_000) as u32;
    day_ms.to_be_bytes()
}

fn static_yuz(leds: u8, rgb: [u8; 3]) -> Result<Vec<u8>, String> {
    let mut data = match leds {
        52 => vec![0x03,0,0,0,0xa7,0,0,0,0xaf,0x61,0x03,0],
        78 => vec![0x03,0,0,0,0xf7,0,0,0,0xfa,0x61,0x03,0],
        116 => vec![0x03,0,0,0,0xe7,0,0,0,0xbe,0x86,0x03,0x01,0],
        132 => vec![0x03,0,0,0,0xb7,0,0,0,0xba,0x86,0x03,0x01,0],
        _ => return Err(format!("Số LED L-Wireless chưa hỗ trợ: {leds}")),
    };
    data[5..8].copy_from_slice(&rgb);
    Ok(data)
}

fn send_static(tx: &Tx, group: Group, rgb: [u8; 3]) -> Result<(), String> {
    let compressed = static_yuz(group.leds, rgb)?;
    let id = effect_id();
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

    // Firmware expects the metadata frame four times before the payload.
    for _ in 0..4 { tx.rf(group.rx, &header)?; thread::sleep(Duration::from_millis(20)); }
    let mut payload = [0u8; 240];
    payload[0] = 18;
    payload[1] = 32;
    payload[2..8].copy_from_slice(&group.mac);
    payload[8..14].copy_from_slice(&MASTER);
    payload[14..18].copy_from_slice(&id);
    payload[18] = 1;
    payload[19] = 2;
    payload[20..20 + compressed.len()].copy_from_slice(&compressed);
    tx.rf(group.rx, &payload)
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
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

pub fn apply(target: &str, effect: &str, color: &str) -> Result<String, String> {
    if !matches!(effect, "static" | "off") {
        return Err("Backend trực tiếp hiện hỗ trợ Tĩnh và Tắt; hiệu ứng động đang được chuyển sang RF native".into());
    }
    let n = u32::from_str_radix(color, 16).map_err(|_| "Màu RGB không hợp lệ")?;
    let rgb = if effect == "off" { [0,0,0] } else { [(n >> 16) as u8, (n >> 8) as u8, n as u8] };
    let tx = open_tx()?;
    let groups: Vec<Group> = GROUPS.into_iter().filter(|g| match target {
        "fans" => g.fan,
        "strimer" => !g.fan,
        "lian" => true,
        _ => false,
    }).collect();
    if groups.is_empty() { return Err("Nhóm L-Wireless không hợp lệ".into()); }
    for group in groups { send_static(&tx, group, rgb)?; thread::sleep(Duration::from_millis(35)); }
    save_controller_state(&tx)?;
    Ok(format!("Đã gửi trực tiếp {} qua WinUSB · không cần L-Connect", if effect == "off" { "lệnh tắt" } else { "màu tĩnh" }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn static_templates_match_led_lengths() {
        for leds in [52,78,116,132] {
            let data = super::static_yuz(leds, [0x11,0x22,0x33]).unwrap();
            assert_eq!(&data[5..8], &[0x11,0x22,0x33]);
        }
    }

    #[test]
    #[ignore = "changes physical L-Wireless lighting"]
    fn direct_static_red_all_groups() {
        super::apply("lian", "static", "FF0000").expect("direct L-Wireless failed");
    }
}
