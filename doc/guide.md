# PCUC guide

**English** | [简体中文](guide.zh-CN.md)

## Usage

**Find out why the PC got hot**

1. Open **Live**, choose **CPU** or **GPU** at the top, and pick a time range of up to 24 hours.
2. Point at a triangle on the chart, or click an entry under **Rapid rises**, to see the apps that got busier.
3. To keep the data, click **Save last 5 min**.

**Check a Curve Optimizer change**

1. Before the change, open **Tuning → Test…** and run a test. It is recorded automatically.
2. Change the setting in the BIOS and run the same test again.
3. In **Tuning**, choose the new recording and the old one to compare. For voltage and temperature curves, compare them under **Recordings** instead.

| Test | All cores (Cinebench R23) | Each core (CoreCycler) |
| --- | --- | --- |
| Quick | 5 min | 2 min |
| Full | 10 min | 6 min |

> [!WARNING]
> Stability tests put the CPU under heavy load. If an undervolt is unstable, the PC may crash. Save your work first. Passing a test does not prove that the system is stable.

**Check whether a GPU overclock or undervolt is stable**

Record while you play. If the GPU driver reports an error, **Live** and **Recordings** list the time, the app that was using the GPU, and the clock, voltage, temperature and power just before it. The driver or the app itself can also cause errors, so a single one doesn't prove that your GPU settings are at fault.

**Show temperatures on the taskbar**

The CPU temperature is shown next to the clock. It turns red within 5°C of the temperature limit, if the CPU reports one. Click it to open PCUC. Under **Settings** you can add CPU power, GPU temperature and GPU power, or turn the numbers off. Windows may hide new icons: click **^** and drag the number onto the taskbar.

## How it works

```mermaid
flowchart LR
    HW["CPU, GPU, motherboard sensors"] --> Probe["Hardware probe<br>C# / .NET"]
    Win["Windows: processes, foreground app, WHEA errors"] --> Recorder
    Probe --> Recorder["Recorder<br>Rust"]
    Recorder --> DB[("SQLite")]
    DB --> API["Local API<br>127.0.0.1:18787"]
    API --> UI["App window<br>Tauri + React"]
```

The recorder runs in the background with administrator rights, which reading CPU sensors requires. The app window can be closed without stopping it. If you turn off **Start with Windows** in **Settings**, it starts when you open PCUC instead.

| Data | How often | Source |
| --- | --- | --- |
| Temperature, power, clocks, voltage, fans | 1 s | LibreHardwareMonitor, AMD Ryzen Master Monitoring SDK (optional), NVIDIA NVML |
| CPU and memory usage by app, foreground app | 0.5 s | Windows |
| CPU time of programs too short-lived for the scan | When they exit | Windows process events |
| GPU usage by app | 2 s | Windows performance counters |
| Hardware errors (WHEA), GPU driver errors | 10 s | Windows event log |

**How results are decided**

- **Rapid rise:** the temperature goes up by 8°C or more within 10 seconds.
- **Likely cause:** each app's average usage during the rise is compared with the 10 seconds before it. The apps that increased most are listed. This shows what happened at the same time, not proof of cause.
- **Full load:** a core is active at least 80% of the time.
- **At the limit:** a reading reaches 98% of its limit.
- **Slower than its group:** the core's clock is more than 3% below the median of its CCD while all cores in that CCD are under full load. On Intel CPUs with two core types, P-cores and E-cores are compared separately.

**Storage:** live data is kept for 24 hours and at most 2 GB. Saved recordings are kept until you delete them.

**Overhead:** on the test PC, the recorder and the probe together used about 3–4% of one CPU core and 90 MB of memory.

## Known limitations

- Sensors are read once a second. Shorter peaks in clock, power or voltage are not visible.
- Core voltage is shared by all cores and can't be used to compare single cores.
- Intel support is experimental. Clock, temperature and usage per core and the PL1 and PL2 limits are read, but nothing has been checked on real hardware. Undervolt settings and per-core power are not available, and effective clocks are estimated from clock and usage.
- Core numbers start at 0 and have no gaps. BIOS numbering may differ, so check before changing a single core.

## Privacy and security

- Everything is stored on your PC in `%LOCALAPPDATA%\PCUC`, including app names and window titles. PCUC has no account and sends no usage statistics.
- Data leaves your PC only when you ask the AI a question. The data needed for the answer goes to the service you chose. App names are included; window titles are not.
- The API key is encrypted with Windows (DPAPI).
- PCUC never changes BIOS, CPU or fan settings.
- The local API only listens on this PC and rejects requests from other websites. It has no password, so other programs on this PC can read the data.
- Test tools are downloaded only when you ask for them, checked against a known hash or the publisher's signature, and run without administrator rights.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| CPU temperature or power is missing | Open **Settings → Check what can be read** and install the driver if offered |
| Power limits or per-core temperatures are missing on AMD | Install the AMD Ryzen Master Monitoring SDK from the same page, then click **Check again** |
| "Can't reach the recorder" | Restart the PC. If that doesn't help, reinstall PCUC |
| The installer reports a problem | See `%LOCALAPPDATA%\PCUC\setup.log` |

For anything else, open an [issue](https://github.com/Harrrryz/PCUC/issues) with your CPU, graphics card and Windows version. Exported reports contain app names, so check them before sharing.
