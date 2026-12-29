/// 主板型号，用来说明 BIOS 里的设置在哪里；读不到时为空。
#[cfg(windows)]
pub fn read_board_name() -> Option<String> {
    use windows::{
        core::w,
        Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
    };

    let mut buffer = [0u16; 256];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: size 是 buffer 的字节数，系统不会写出范围。
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\BIOS"),
            w!("BaseBoardProduct"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    let length = buffer.iter().position(|letter| *letter == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]).trim().to_string()).filter(|name| !name.is_empty())
}

#[cfg(not(windows))]
pub fn read_board_name() -> Option<String> {
    None
}
