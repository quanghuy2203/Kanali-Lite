//! Direct RGB control for the supported Zotac RTX 4070 Ti Trinity.
//!
//! The card exposes its Spectra V2 controller on the NVIDIA GPU I2C bus.  We
//! deliberately whitelist the complete PCI identity before writing anything;
//! this is not a generic I2C scanner.

use libloading::{Library, Symbol};
use std::{ffi::c_void, mem, ptr};

type NvStatus = i32;
type GpuHandle = *mut c_void;
type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
type Initialize = unsafe extern "C" fn() -> NvStatus;
type Unload = unsafe extern "C" fn() -> NvStatus;
type EnumPhysicalGpus = unsafe extern "C" fn(*mut GpuHandle, *mut i32) -> NvStatus;
type GetPciIdentifiers =
    unsafe extern "C" fn(GpuHandle, *mut u32, *mut u32, *mut u32, *mut u32) -> NvStatus;
type I2cWriteEx = unsafe extern "C" fn(GpuHandle, *mut NvI2cInfoV3, *mut u32) -> NvStatus;

const NVAPI_OK: NvStatus = 0;
const NVIDIA_VENDOR: u16 = 0x10DE;
const RTX_4070_TI: u16 = 0x2782;
const ZOTAC_VENDOR: u16 = 0x19DA;
const ZOTAC_TRINITY_SUBSYSTEM: u16 = 0x1696;
const ZOTAC_I2C_ADDRESS: u8 = 0x49 << 1;

#[repr(C)]
struct NvI2cInfoV3 {
    version: u32,
    display_mask: u32,
    is_ddc_port: u8,
    i2c_dev_address: u8,
    i2c_reg_address: *mut u8,
    reg_addr_size: u32,
    data: *mut u8,
    size: u32,
    i2c_speed: u32,
    i2c_speed_khz: u32,
    port_id: u8,
    is_port_id_set: u32,
}

impl NvI2cInfoV3 {
    fn write(data: &mut [u8]) -> Self {
        Self {
            version: (3 << 16) | mem::size_of::<Self>() as u32,
            display_mask: 0,
            is_ddc_port: 0,
            i2c_dev_address: ZOTAC_I2C_ADDRESS,
            i2c_reg_address: ptr::null_mut(),
            reg_addr_size: 0,
            data: data.as_mut_ptr(),
            size: data.len() as u32,
            i2c_speed: 0xFFFF,
            i2c_speed_khz: 0, // NVIDIA default speed
            port_id: 1,
            is_port_id_set: 1,
        }
    }
}

struct NvApi {
    _library: Library,
    unload: Unload,
    enum_gpus: EnumPhysicalGpus,
    pci_ids: GetPciIdentifiers,
    i2c_write: I2cWriteEx,
}

impl NvApi {
    fn load() -> Result<Self, String> {
        unsafe {
            let library = Library::new("nvapi64.dll")
                .map_err(|e| format!("Không tải được driver NVIDIA NVAPI: {e}"))?;
            let query: Symbol<QueryInterface> = library
                .get(b"nvapi_QueryInterface\0")
                .map_err(|e| format!("Driver NVIDIA thiếu NVAPI QueryInterface: {e}"))?;
            let get = |id, name: &str| {
                let address = query(id);
                (!address.is_null())
                    .then_some(address)
                    .ok_or_else(|| format!("Driver NVIDIA thiếu hàm {name}"))
            };
            let initialize: Initialize = mem::transmute(get(0x0150_E828, "Initialize")?);
            let unload: Unload = mem::transmute(get(0xD22B_DD7E, "Unload")?);
            let enum_gpus: EnumPhysicalGpus = mem::transmute(get(0xE5AC_921F, "EnumPhysicalGPUs")?);
            let pci_ids: GetPciIdentifiers = mem::transmute(get(0x2DDF_B66E, "GetPCIIdentifiers")?);
            let i2c_write: I2cWriteEx = mem::transmute(get(0x283A_C65A, "I2CWriteEx")?);
            status(initialize(), "khởi tạo NVAPI")?;
            Ok(Self {
                _library: library,
                unload,
                enum_gpus,
                pci_ids,
                i2c_write,
            })
        }
    }

    fn zotac_gpu(&self) -> Result<GpuHandle, String> {
        let mut handles = [ptr::null_mut(); 64];
        let mut count = 0_i32;
        unsafe {
            status(
                (self.enum_gpus)(handles.as_mut_ptr(), &mut count),
                "liệt kê GPU",
            )?;
        }
        for &handle in handles.iter().take(count.max(0) as usize) {
            let (mut device, mut subsystem, mut revision, mut external) = (0, 0, 0, 0);
            let ok = unsafe {
                (self.pci_ids)(
                    handle,
                    &mut device,
                    &mut subsystem,
                    &mut revision,
                    &mut external,
                )
            } == NVAPI_OK;
            if ok
                && device as u16 == NVIDIA_VENDOR
                && (device >> 16) as u16 == RTX_4070_TI
                && subsystem as u16 == ZOTAC_VENDOR
                && (subsystem >> 16) as u16 == ZOTAC_TRINITY_SUBSYSTEM
            {
                return Ok(handle);
            }
        }
        Err("Không tìm thấy Zotac RTX 4070 Ti Trinity (10DE:2782 / 19DA:1696)".into())
    }

    fn write(&self, gpu: GpuHandle, packet: &mut [u8]) -> Result<(), String> {
        let mut info = NvI2cInfoV3::write(packet);
        let mut unknown = 0;
        let result = unsafe { (self.i2c_write)(gpu, &mut info, &mut unknown) };
        status(result, "ghi RGB Zotac qua NVIDIA I²C")
    }
}

impl Drop for NvApi {
    fn drop(&mut self) {
        unsafe {
            (self.unload)();
        }
    }
}

fn status(value: NvStatus, operation: &str) -> Result<(), String> {
    if value == NVAPI_OK {
        Ok(())
    } else {
        Err(format!("Không thể {operation} (NVAPI {value})"))
    }
}

pub fn apply(effect: &str, color: &str, speed: u8, brightness: u8) -> Result<(), String> {
    let rgb = u32::from_str_radix(color, 16).map_err(|_| "Màu GPU không hợp lệ")?;
    let api = NvApi::load()?;
    let gpu = api.zotac_gpu()?;

    if effect == "off" {
        let mut off = command(false, 0, 0, [0, 0, 0], 0, 0);
        return api.write(gpu, &mut off);
    }

    let mode = match effect {
        "static" => 0,
        "breathing" => 1,
        // Fade changes the full spectrum smoothly on this one-zone card.
        "rainbow" | "cycle" => 2,
        "strobe" => 3,
        "comet" => 7,
        "breathing_rainbow" => 8,
        "comet_rainbow" => 24,
        "gpu_wink" => 3,
        "gpu_flash" => 4,
        "gpu_random" => 6,
        "gpu_slide" => 7,
        "gpu_rainbow" => 8,
        "gpu_marquee" => 9,
        "gpu_drip" => 10,
        "gpu_path" => 24,
        _ => return Err(format!("GPU Zotac không hỗ trợ hiệu ứng {effect}")),
    };
    let rgb = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    // Zotac ignores SetMode while the circuit is off. Wake it first, then save
    // the same configuration for both idle and loaded GPU states.
    let mut on = command(true, 0, 0, [0, 0, 0], 0, 0);
    api.write(gpu, &mut on)?;
    // Match the common logarithmic 8.0 s -> 0.8 s cycle used by L-Wireless.
    // Zotac uses 1 as fastest and 100 as slowest, so translate the requested
    // cycle duration instead of passing the UI percentage through directly.
    let normalized = (speed.clamp(1, 100) - 1) as f32 / 99.0;
    let period_ms = 8000.0 * (800.0_f32 / 8000.0).powf(normalized);
    let hw_speed = (1.0 + (period_ms - 800.0) * 99.0 / 7200.0)
        .round()
        .clamp(1.0, 100.0) as u8;
    for active in [0, 1] {
        let mut packet = command(true, mode, active, rgb, hw_speed, brightness.min(100));
        // Keep the optional external circuit disabled; this Trinity has only
        // its internal synchronized zone.
        if matches!(mode, 8..=10) {
            packet[16] = 1;
        }
        api.write(gpu, &mut packet)?;
    }
    Ok(())
}

fn command(on: bool, mode: u8, active: u8, rgb: [u8; 3], speed: u8, brightness: u8) -> [u8; 21] {
    [
        0xA0, on as u8, 0, 0, 0, active, 1, mode, rgb[0], rgb[1], rgb[2], speed, brightness, 0, 0,
        1, 0, 0, 0, 0, 0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_matches_zotac_v2_layout() {
        let packet = command(true, 1, 0, [0x12, 0x34, 0x56], 20, 75);
        assert_eq!(&packet[..8], &[0xA0, 1, 0, 0, 0, 0, 1, 1]);
        assert_eq!(&packet[8..14], &[0x12, 0x34, 0x56, 20, 75, 0]);
        assert_eq!(packet[15], 1);
    }

    #[test]
    fn nvapi_i2c_v3_layout_is_correct_on_x64() {
        assert_eq!(mem::size_of::<NvI2cInfoV3>(), 64);
    }

    #[test]
    #[ignore = "changes the physical Zotac GPU lighting"]
    fn direct_gpu_wink_effect() {
        apply("gpu_wink", "00FFFF", 50, 80).expect("direct Zotac effect failed");
    }
}
