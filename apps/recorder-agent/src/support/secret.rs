//! 用 Windows 登录账户加密，换一台电脑或换一个账户都解不开。

#[cfg(windows)]
pub fn protect(text: &str) -> anyhow::Result<Vec<u8>> {
    use windows::{core::PCWSTR, Win32::Security::Cryptography::CryptProtectData};
    convert(text.as_bytes(), |input, output| unsafe {
        CryptProtectData(input, PCWSTR::null(), None, None, None, 0, output)
    })
}

#[cfg(windows)]
pub fn unprotect(data: &[u8]) -> anyhow::Result<String> {
    use windows::Win32::Security::Cryptography::CryptUnprotectData;
    let text = convert(data, |input, output| unsafe {
        CryptUnprotectData(input, None, None, None, None, 0, output)
    })?;
    Ok(String::from_utf8(text)?)
}

#[cfg(windows)]
fn convert(
    data: &[u8],
    run: impl FnOnce(
        *const windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
        *mut windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
    ) -> windows::core::Result<()>,
) -> anyhow::Result<Vec<u8>> {
    use windows::Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    run(&input, &mut output)?;
    // SAFETY: 成功后 output 指向系统分配的内存，复制后按要求释放。
    unsafe {
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
        Ok(result)
    }
}

#[cfg(not(windows))]
pub fn protect(_text: &str) -> anyhow::Result<Vec<u8>> {
    anyhow::bail!("encrypted storage is only supported on Windows")
}

#[cfg(not(windows))]
pub fn unprotect(_data: &[u8]) -> anyhow::Result<String> {
    anyhow::bail!("encrypted storage is only supported on Windows")
}
