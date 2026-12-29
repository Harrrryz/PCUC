#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProcessAppIdentity {
    pub group_key: String,
    pub group_label: String,
}

/// 编译工具和更新程序的产品名都是 Visual Studio，会让人以为打开了那个软件。
fn resolve_developer_tool(exe_path: Option<&str>, process_name: &str) -> Option<ResolvedProcessAppIdentity> {
    if !exe_path?.to_ascii_lowercase().contains("microsoft visual studio") {
        return None;
    }
    let (group_key, group_label) = match process_name.trim().to_ascii_lowercase().as_str() {
        "cl.exe" | "link.exe" | "lib.exe" | "ml64.exe" | "mspdbsrv.exe" | "vctip.exe" => ("tool:msvc", "C++ build tools"),
        "backgrounddownload.exe" => ("tool:visual-studio-update", "Visual Studio updates"),
        _ => return None,
    };
    Some(ResolvedProcessAppIdentity { group_key: group_key.into(), group_label: group_label.into() })
}

#[cfg(not(windows))]
pub fn resolve_process_app_identity(
    _pid: u32,
    _exe_path: Option<&str>,
    _process_name: &str,
) -> Option<ResolvedProcessAppIdentity> {
    None
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;

    use super::{resolve_developer_tool, ResolvedProcessAppIdentity};

    const ERROR_SUCCESS: i32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct LangAndCodePage {
        language: u16,
        code_page: u16,
    }

    struct HandleGuard(Handle);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetApplicationUserModelId(
            process: Handle,
            application_user_model_id_length: *mut u32,
            application_user_model_id: *mut u16,
        ) -> i32;
        fn GetPackageFamilyName(
            process: Handle,
            package_family_name_length: *mut u32,
            package_family_name: *mut u16,
        ) -> i32;
    }

    #[link(name = "version")]
    extern "system" {
        fn GetFileVersionInfoSizeW(filename: *const u16, handle: *mut u32) -> u32;
        fn GetFileVersionInfoW(
            filename: *const u16,
            handle: u32,
            len: u32,
            data: *mut c_void,
        ) -> i32;
        fn VerQueryValueW(
            block: *const c_void,
            sub_block: *const u16,
            buffer: *mut *mut c_void,
            len: *mut u32,
        ) -> i32;
    }

    #[derive(Debug, Clone, Default)]
    struct VersionStrings {
        product_name: Option<String>,
        company_name: Option<String>,
    }

    pub fn resolve_process_app_identity(
        pid: u32,
        exe_path: Option<&str>,
        process_name: &str,
    ) -> Option<ResolvedProcessAppIdentity> {
        if process_name.trim().eq_ignore_ascii_case("explorer.exe") {
            return None;
        }

        if let Some(identity) = resolve_developer_tool(exe_path, process_name) {
            return Some(identity);
        }

        let version_strings = exe_path.and_then(load_version_strings).unwrap_or_default();
        let process = open_process(pid);
        let package_family_name = process
            .as_ref()
            .and_then(|process| query_process_string(process.0, GetPackageFamilyName));

        if let Some(package_family_name) = package_family_name {
            return Some(ResolvedProcessAppIdentity {
                group_key: format!("pfn:{}", package_family_name.to_ascii_lowercase()),
                group_label: prettify_package_family_name(&package_family_name),
            });
        }

        let application_user_model_id = process
            .as_ref()
            .and_then(|process| query_process_string(process.0, GetApplicationUserModelId));

        if let Some(application_user_model_id) = application_user_model_id {
            return Some(ResolvedProcessAppIdentity {
                group_key: format!("aumid:{}", application_user_model_id.to_ascii_lowercase()),
                group_label: version_strings
                    .product_name
                    .clone()
                    .unwrap_or_else(|| process_name.to_string()),
            });
        }

        if let Some(product_name) = version_strings.product_name {
            return Some(ResolvedProcessAppIdentity {
                group_key: format!(
                    "product:{}:{}",
                    normalize_identity_component(version_strings.company_name.as_deref().unwrap_or("")),
                    normalize_identity_component(&product_name)
                ),
                group_label: product_name,
            });
        }

        None
    }

    fn open_process(pid: u32) -> Option<HandleGuard> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }

        Some(HandleGuard(handle))
    }

    fn query_process_string(
        process: Handle,
        query: unsafe extern "system" fn(Handle, *mut u32, *mut u16) -> i32,
    ) -> Option<String> {
        let mut len = 0_u32;
        let rc = unsafe { query(process, &mut len, std::ptr::null_mut()) };
        if rc != ERROR_INSUFFICIENT_BUFFER || len == 0 {
            return None;
        }

        let mut buffer = vec![0_u16; len as usize];
        let rc = unsafe { query(process, &mut len, buffer.as_mut_ptr()) };
        if rc != ERROR_SUCCESS || len == 0 {
            return None;
        }

        let end = len.saturating_sub(1) as usize;
        Some(String::from_utf16_lossy(&buffer[..end]))
            .filter(|value| !value.trim().is_empty())
    }

    fn load_version_strings(exe_path: &str) -> Option<VersionStrings> {
        let path = wide_null(exe_path);
        let mut handle = 0_u32;
        let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), &mut handle) };
        if size == 0 {
            return None;
        }

        let mut data = vec![0_u8; size as usize];
        let ok = unsafe {
            GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast::<c_void>())
        };
        if ok == 0 {
            return None;
        }

        let translations = query_translations(&data);
        let product_name = translations
            .iter()
            .find_map(|translation| query_version_string(&data, translation, "ProductName"))
            .or_else(|| query_version_string(&data, &LangAndCodePage { language: 0x0409, code_page: 0x04b0 }, "ProductName"));
        let company_name = translations
            .iter()
            .find_map(|translation| query_version_string(&data, translation, "CompanyName"))
            .or_else(|| query_version_string(&data, &LangAndCodePage { language: 0x0409, code_page: 0x04b0 }, "CompanyName"));

        if product_name.is_none() && company_name.is_none() {
            return None;
        }

        Some(VersionStrings {
            product_name,
            company_name,
        })
    }

    fn query_translations(data: &[u8]) -> Vec<LangAndCodePage> {
        let mut value = std::ptr::null_mut::<c_void>();
        let mut len = 0_u32;
        let query = wide_null(r"\VarFileInfo\Translation");
        let ok = unsafe {
            VerQueryValueW(
                data.as_ptr().cast::<c_void>(),
                query.as_ptr(),
                &mut value,
                &mut len,
            )
        };
        if ok == 0 || value.is_null() || len < std::mem::size_of::<LangAndCodePage>() as u32 {
            return vec![];
        }

        let count = len as usize / std::mem::size_of::<LangAndCodePage>();
        unsafe { std::slice::from_raw_parts(value.cast::<LangAndCodePage>(), count) }.to_vec()
    }

    fn query_version_string(
        data: &[u8],
        translation: &LangAndCodePage,
        field_name: &str,
    ) -> Option<String> {
        let query = wide_null(&format!(
            r"\StringFileInfo\{:04x}{:04x}\{}",
            translation.language,
            translation.code_page,
            field_name
        ));
        let mut value = std::ptr::null_mut::<c_void>();
        let mut len = 0_u32;
        let ok = unsafe {
            VerQueryValueW(
                data.as_ptr().cast::<c_void>(),
                query.as_ptr(),
                &mut value,
                &mut len,
            )
        };
        if ok == 0 || value.is_null() || len == 0 {
            return None;
        }

        let wide = unsafe { std::slice::from_raw_parts(value.cast::<u16>(), len as usize) };
        let end = wide.iter().position(|value| *value == 0).unwrap_or(wide.len());
        let text = String::from_utf16_lossy(&wide[..end]).trim().to_string();
        if text.is_empty() {
            return None;
        }

        Some(text)
    }

    fn prettify_package_family_name(package_family_name: &str) -> String {
        let package_name = package_family_name
            .split('_')
            .next()
            .unwrap_or(package_family_name);
        let tail = package_name.rsplit('.').next().unwrap_or(package_name);
        split_pascal_case(tail)
            .replace(" Win", "")
            .trim()
            .to_string()
    }

    fn split_pascal_case(value: &str) -> String {
        let mut output = String::with_capacity(value.len());
        let mut previous_is_lowercase = false;
        for ch in value.chars() {
            if !output.is_empty() && ch.is_ascii_uppercase() && previous_is_lowercase {
                output.push(' ');
            }
            if ch == '_' || ch == '-' {
                output.push(' ');
                previous_is_lowercase = false;
                continue;
            }
            previous_is_lowercase = ch.is_ascii_lowercase() || ch.is_ascii_digit();
            output.push(ch);
        }
        output
    }

    fn normalize_identity_component(value: &str) -> String {
        let normalized = value
            .trim()
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() {
                    ch.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>();
        normalized.trim_matches('-').to_string()
    }

    fn wide_null(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

#[cfg(windows)]
pub use windows_impl::resolve_process_app_identity;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_compilers_apart_from_the_visual_studio_editor() {
        let label = |path: &str, name: &str| resolve_developer_tool(Some(path), name).map(|identity| identity.group_label);
        let directory = r"C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\bin";
        assert_eq!(label(directory, "link.exe").as_deref(), Some("C++ build tools"));
        assert_eq!(label(directory, "BackgroundDownload.exe").as_deref(), Some("Visual Studio updates"));
        assert_eq!(label(directory, "devenv.exe"), None);
        // Git 自带的 link.exe 是另一个程序。
        assert_eq!(label(r"C:\Program Files\Git\usr\bin", "link.exe"), None);
    }
}