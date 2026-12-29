# PCUC

[简体中文](README.zh-CN.md)

PCUC records your Windows PC's temperatures, power draw and per-app usage. It helps you find out why the PC suddenly got hot, and helps you tune each CPU core.

The app is available in English and Simplified Chinese. Switch languages in Settings.

![Live page](doc/images/live.png)

## Features

- **Find what caused a temperature rise**: when the temperature jumps, PCUC lists the apps that got busier at that moment. The last 24 hours are always recorded, so there is nothing to start in advance.
- **Analyze a recording**: see how each core's clock speed was distributed, and whether the CPU was held back by its power, current or temperature limit. You can compare two recordings and export a report.
- **Test stability**: run Cinebench R23 for all cores, or CoreCycler for one core at a time, and see which core failed.
- **See the effect of undervolting**: on Ryzen 9000 desktop CPUs, each core's Curve Optimizer (CO) value is read automatically. On other Ryzen CPUs you can enter the values yourself.
- **Ask an AI (optional)**: add your own API key and ask questions about this PC's data, including how to set the fans. Works with DeepSeek and other services that offer an OpenAI-compatible API.

PCUC only reads data. It never changes BIOS, CPU or fan settings.

| Recording analysis | Tuning |
| --- | --- |
| ![Recording analysis](doc/images/analysis.png) | ![Tuning](doc/images/tuning.png) |

## Install

You need 64-bit Windows and an administrator account.

1. Download `PCUC_<version>_x64-setup.exe` from [Releases](https://github.com/Harrrryz/PCUC/releases) and open it.
2. The installer is not code-signed, so Windows may show "Windows protected your PC". Choose **More info → Run anyway**.
3. Follow the installer, then open PCUC from the desktop. On first launch it checks whether it can read your hardware, and offers to install the driver if it is missing.

After that, PCUC records in the background whenever you sign in to Windows. To update, install the new version over the old one. Your recordings are kept.

### What gets installed

- The [PawnIO](https://pawnio.eu/) driver, used to read CPU temperature and power. Skipped if you already have it.
- AMD Ryzen Master Monitoring SDK: **optional and not included in the installer**. Without it, power limits and per-core temperatures are not available on AMD PCs. The check page has a button that opens AMD's download page.

### Uninstall

Uninstall PCUC from **Installed apps** in Windows Settings. Your recordings and the PawnIO driver are kept. If you don't need the recordings, delete the `%LOCALAPPDATA%\PCUC` folder.

## Supported hardware

PCUC is currently built for AMD Ryzen desktop CPUs and NVIDIA graphics cards. It has been fully tested on a Ryzen 9 9900X with an RTX 5070 Ti.

Not yet adapted:

- **Intel CPUs**: only basic temperature, power and app usage. Per-core data and power limits are not supported yet.
- **AMD and Intel graphics cards**: generic readings only, so some data may be missing.
- **Laptops**: no special handling for battery power or the manufacturer's power modes.

## Privacy

Data stays on your PC and is not uploaded. Only if you add an API key and ask the AI a question is related data sent to the AI service you chose. That includes app names, but not window titles.

## Development

| Directory | Contents |
| --- | --- |
| `apps/recorder-agent` | Background recorder and local API, Rust + SQLite |
| `apps/hardware-probe` | Reads hardware data, C# / .NET 10 |
| `apps/desktop` | User interface, Tauri 2 + React + TypeScript |
| `crates/contracts` | Data formats shared by the recorder and the probe |
| `installer` | Installer |

You need Rust, the .NET 10 SDK and Bun.

```powershell
# Run the tests
cargo test --workspace
dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj
cd apps/desktop; bun install; bun run test:run

# Build the installer (from the repository root)
.\scripts\windows\build-installer.ps1

# Build and install on this PC (administrator terminal)
.\scripts\windows\install-autostart.ps1
```

See [doc/api.md](doc/api.md) for the API and [doc/README.md](doc/README.md) for other documents.
