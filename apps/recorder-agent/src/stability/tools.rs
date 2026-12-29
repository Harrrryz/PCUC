use std::path::{Path, PathBuf};

use crate::stability::Tool;

const SEARCH_DEPTH: usize = 3;
const CINEBENCH_MAJOR_VERSION: u16 = 23;

impl Tool {
    pub const ALL: [Self; 2] = [Self::Cinebench, Self::Corecycler];

    pub fn id(self) -> &'static str {
        match self {
            Self::Cinebench => "cinebench",
            Self::Corecycler => "corecycler",
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Cinebench => "Cinebench.exe",
            Self::Corecycler => "script-corecycler.ps1",
        }
    }

    /// 只认 R23：其他版本的分数不能互相比较。
    pub fn is_usable(self, path: &Path) -> bool {
        let has_name = path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(self.file_name()));
        has_name
            && path.is_file()
            && match self {
                Self::Cinebench => file_major_version(path) == Some(CINEBENCH_MAJOR_VERSION),
                Self::Corecycler => [r"test_programs\p95\prime95.exe", r"tools\APICID.exe"]
                    .iter()
                    .all(|needed| path.with_file_name(needed).is_file()),
            }
    }
}

/// PCUC 下载的工具放在这里，和用户自己的文件分开。
pub fn tools_directory() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"PCUC\tools"))
}

/// 先用记住的位置，再找 PCUC 下载的，最后找桌面、下载和文档。
pub fn find_tool(tool: Tool, saved: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = saved.filter(|path| tool.is_usable(path)) {
        return Some(path.to_path_buf());
    }
    tools_directory()
        .into_iter()
        .chain(user_folders())
        .find_map(|directory| search(tool, &directory, SEARCH_DEPTH))
}

/// 用户可以给文件夹，也可以直接给程序文件。
pub fn resolve_tool(tool: Tool, path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        search(tool, path, SEARCH_DEPTH)
    } else {
        tool.is_usable(path).then(|| path.to_path_buf())
    }
}

fn search(tool: Tool, directory: &Path, depth: usize) -> Option<PathBuf> {
    let candidate = directory.join(tool.file_name());
    if tool.is_usable(&candidate) {
        return Some(candidate);
    }
    if depth == 0 {
        return None;
    }
    std::fs::read_dir(directory)
        .ok()?
        .flatten()
        // 不跟随链接，避免绕圈。
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .find_map(|entry| search(tool, &entry.path(), depth - 1))
}

/// 桌面、下载和文档的真实位置；它们可能被 OneDrive 或用户移到别处。
#[cfg(windows)]
pub fn user_folders() -> Vec<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };

    [FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Documents]
        .iter()
        .filter_map(|folder| {
            // SAFETY: 返回的字符串由系统分配，复制后按要求释放。
            unsafe {
                let path = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
                let copied = path.to_string();
                CoTaskMemFree(Some(path.0.cast()));
                Some(PathBuf::from(copied.ok()?))
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn user_folders() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
fn file_major_version(path: &Path) -> Option<u16> {
    use windows::{
        core::{w, HSTRING},
        Win32::Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
        },
    };

    let path = HSTRING::from(path.as_os_str());
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    let mut info = std::ptr::null_mut();
    let mut length = 0;
    // SAFETY: 返回的指针指向 data 内部，使用期间 data 一直有效。
    unsafe {
        GetFileVersionInfoW(&path, 0, size, data.as_mut_ptr().cast()).ok()?;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut info, &mut length).as_bool()
            || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some((info.dwFileVersionMS >> 16) as u16)
    }
}

#[cfg(not(windows))]
fn file_major_version(_path: &Path) -> Option<u16> {
    None
}
