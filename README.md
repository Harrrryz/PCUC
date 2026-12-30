# PCUC

**English** | [简体中文](README.zh-CN.md)

PCUC records your PC's temperatures, power and clocks together with what your apps are doing. Use it to find out why your PC suddenly got hot, and to see what your CPU tuning really changed.

![Live page](doc/images/live.png)

## Features

- Always keeps the last 24 hours, so you can look back after something happened
- Marks rapid temperature rises and shows which apps got busier
- Shows clock, temperature, power and hardware errors for every CPU core
- Reads Curve Optimizer values on Ryzen 9000 desktop CPUs and compares recordings before and after a change
- Runs stability tests with Cinebench R23 and CoreCycler
- Answers questions about your data with an AI service of your choice (optional)

PCUC only reads data. It never changes BIOS, CPU or fan settings.

| Recording analysis | Tuning |
| --- | --- |
| ![Recording analysis](doc/images/analysis.png) | ![Tuning](doc/images/tuning.png) |

## Installation

There is no release yet. For now, build the installer from source.

You need 64-bit Windows, Rust, the .NET 10 SDK and [Bun](https://bun.sh/).

```powershell
git clone https://github.com/Harrrryz/PCUC.git
cd PCUC
.\scripts\windows\build-installer.ps1
```

Then run the setup file from `apps/desktop/src-tauri/target/release/bundle/nsis`. It also installs the [PawnIO](https://pawnio.eu/) driver, which is needed to read CPU sensors.

See the [guide](doc/guide.md) for how to use PCUC, how it works and troubleshooting.

## Supported hardware

PCUC is developed for AMD Ryzen desktop CPUs and NVIDIA graphics cards, and tested on a Ryzen 9 9900X with an RTX 5070 Ti. Intel CPU support is experimental and has not been tested on real hardware. Laptops and other graphics cards are not fully supported yet; some data may be missing.

## Privacy

Data stays on your PC. It is sent out only when you ask the AI a question, and never includes window titles.

## Development

| Directory | Contents |
| --- | --- |
| `apps/recorder-agent` | Background recorder and local API (Rust) |
| `apps/hardware-probe` | Sensor access (C#) |
| `apps/desktop` | User interface (Tauri, React) |

```powershell
cargo test --workspace
dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj
cd apps/desktop; bun install; bun run test:run
```

See also the [API reference](doc/api.md).

## Acknowledgements

Built with [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor), [PawnIO](https://pawnio.eu/) and [CoreCycler](https://github.com/sp00n/corecycler).
