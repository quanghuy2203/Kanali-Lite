//! Safe wrapper for the vendored MIT-licensed TinyUZ compressor used by the
//! L-Wireless receiver firmware.

use std::os::raw::c_uchar;

extern "C" {
    fn tuz_compress_mem(
        input: *const c_uchar,
        input_len: usize,
        output: *mut c_uchar,
        output_capacity: usize,
        dict_size: usize,
    ) -> usize;
    fn tuz_max_compressed_size(input_len: usize) -> usize;
}

pub fn compress(input: &[u8]) -> Result<Vec<u8>, String> {
    if input.is_empty() {
        return Err("Không thể nén hiệu ứng rỗng".into());
    }
    let capacity = unsafe { tuz_max_compressed_size(input.len()) };
    let mut output = vec![0; capacity];
    let length = unsafe {
        tuz_compress_mem(
            input.as_ptr(),
            input.len(),
            output.as_mut_ptr(),
            output.len(),
            4096,
        )
    };
    if length == 0 {
        return Err("TinyUZ không nén được hiệu ứng".into());
    }
    output.truncate(length);
    Ok(output)
}
