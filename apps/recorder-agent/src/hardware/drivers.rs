use crate::support::language::tr;
use crate::tr_format;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::Context;

/// 安装成功，以及安装成功但要重启电脑。
const INSTALLED_EXIT_CODES: [i32; 2] = [0, 3010];
const RYZEN_MASTER_SDK_PAGE: &str = "https://www.amd.com/en/developer/ryzen-master-monitoring-sdk.html";

/// 读 CPU 温度和功耗都要靠 PawnIO 驱动。
pub fn has_pawnio() -> bool {
    std::env::var_os("ProgramFiles")
        .is_some_and(|directory| Path::new(&directory).join(r"PawnIO\PawnIO.sys").is_file())
}

/// 安装包自带的 PawnIO 官方安装程序，没有改动过。
pub fn bundled_pawnio_setup() -> Option<PathBuf> {
    let setup = std::env::current_exe().ok()?.parent()?.join(r"drivers\PawnIO_setup.exe");
    setup.is_file().then_some(setup)
}

pub fn install_pawnio() -> anyhow::Result<()> {
    let setup = bundled_pawnio_setup().context(tr("The PawnIO installer wasn't found", "没有找到 PawnIO 安装程序"))?;
    let status = Command::new(setup).args(["-install", "-silent"]).status()?;
    anyhow::ensure!(
        status.code().is_some_and(|code| INSTALLED_EXIT_CODES.contains(&code)),
        tr_format!("PawnIO installation failed ({status})", "PawnIO 安装失败（{status}）")
    );
    Ok(())
}

/// 交给资源管理器打开，浏览器才不会带着管理员权限运行。
pub fn open_ryzen_master_sdk_page() -> anyhow::Result<()> {
    Command::new("explorer.exe").arg(RYZEN_MASTER_SDK_PAGE).spawn()?;
    Ok(())
}