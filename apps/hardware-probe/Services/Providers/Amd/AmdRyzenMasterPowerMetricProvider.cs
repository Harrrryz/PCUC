using PCUCHardwareProbe.Models;
using Microsoft.Win32;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;

namespace PCUCHardwareProbe.Services;

public sealed class AmdRyzenMasterPowerMetricProvider(IAmdRyzenMasterAccessor? accessor = null) : IPowerMetricProvider, IDisposable
{
    private readonly IAmdRyzenMasterAccessor _accessor = accessor ?? new ChainedAmdRyzenMasterAccessor(
    [
        new RuntimeAmdRyzenMasterSdkAccessor(),
        new RuntimeAmdRyzenMasterCsvAccessor(),
    ]);
    private static bool DebugEnabled =>
        string.Equals(Environment.GetEnvironmentVariable("PCUC_DEBUG_POWER"), "1", StringComparison.Ordinal);

    public void Dispose()
    {
        (_accessor as IDisposable)?.Dispose();
    }

    public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
    {
        if (!ContainsAmdCpu(readings) || !_accessor.TryReadCurrentSnapshot(out var snapshot))
        {
            yield break;
        }

        var emitsPpt = IsPositiveFiniteMetric(snapshot.PptWatts);
        var emitsPackageTemp = IsPositiveFiniteMetric(snapshot.CpuPackageTemperatureCelsius);
        var emitsEffectiveClock = IsPositiveFiniteMetric(snapshot.CpuEffectiveClockMhz);
        var emitsVcore = IsPositiveFiniteMetric(snapshot.CpuVcoreVolts);
        var emitsCoreSnapshots = snapshot.CpuCoreSnapshots is { Count: > 0 };

        foreach (var reading in readings.Where(reading =>
                     ShouldClaimReading(reading, emitsPpt, emitsPackageTemp, emitsEffectiveClock, emitsVcore)))
        {
            yield return new PowerMetricResult(reading, null);
        }

        if (emitsPpt)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("cpu.ppt.power", snapshot.PptWatts, "W", MetricQualityFlags.Valid));
        }

        if (emitsPackageTemp)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("cpu.package.temp", snapshot.CpuPackageTemperatureCelsius!.Value, "C", MetricQualityFlags.Valid));
        }

        if (emitsEffectiveClock)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("cpu.effective_clock", snapshot.CpuEffectiveClockMhz!.Value, "MHz", MetricQualityFlags.Valid));
        }

        if (emitsVcore)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("cpu.vcore", snapshot.CpuVcoreVolts!.Value, "V", MetricQualityFlags.Valid));
        }

        foreach (var (key, value, unit) in EnumerateLimits(snapshot.Limits))
        {
            if (IsPositiveFiniteMetric(value))
            {
                yield return new PowerMetricResult(null, new MetricSample(key, value, unit, MetricQualityFlags.Valid));
            }
        }

        if (emitsCoreSnapshots)
        {
            foreach (var sample in CreatePerCoreSamples(snapshot.CpuCoreSnapshots!))
            {
                yield return new PowerMetricResult(null, sample);
            }
        }
    }

    private static IEnumerable<(string Key, double Value, string Unit)> EnumerateLimits(AmdRyzenMasterLimits limits)
    {
        yield return ("cpu.ppt.limit", limits.PptLimitWatts, "W");
        yield return ("cpu.tdc.current", limits.TdcAmps, "A");
        yield return ("cpu.tdc.limit", limits.TdcLimitAmps, "A");
        yield return ("cpu.edc.current", limits.EdcAmps, "A");
        yield return ("cpu.edc.limit", limits.EdcLimitAmps, "A");
        yield return ("cpu.temp.limit", limits.TemperatureLimitCelsius, "C");
        yield return ("cpu.clock.limit", limits.MaxClockMhz, "MHz");
    }

    private static bool ContainsAmdCpu(IEnumerable<SensorReading> readings)
    {
        return readings.Any(reading =>
            reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase) &&
            reading.HardwareName.Contains("AMD", StringComparison.OrdinalIgnoreCase));
    }

    private static bool IsCpuPowerReading(SensorReading reading)
    {
        return IsCpuReading(reading, "Power", "Package") ||
            IsCpuReading(reading, "Power", "CPU Package");
    }

    private static bool IsCpuPackageTemperatureReading(SensorReading reading)
    {
        return IsCpuReading(reading, "Temperature", "CPU Package");
    }

    private static bool IsCpuEffectiveClockReading(SensorReading reading)
    {
        return IsCpuReading(reading, "Clock", "Core Effective Clocks");
    }

    private static bool IsCpuVcoreReading(SensorReading reading)
    {
        return IsCpuReading(reading, "Voltage", "CPU VCore");
    }

    private static bool IsCpuReading(SensorReading reading, string sensorType, string sensorName)
    {
        return reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase) &&
            string.Equals(reading.SensorType, sensorType, StringComparison.OrdinalIgnoreCase) &&
            string.Equals(reading.SensorName, sensorName, StringComparison.OrdinalIgnoreCase);
    }

    private static bool ShouldClaimReading(
        SensorReading reading,
        bool emitsPpt,
        bool emitsPackageTemp,
        bool emitsEffectiveClock,
        bool emitsVcore)
    {
        return emitsPpt && IsCpuPowerReading(reading) ||
            emitsPackageTemp && IsCpuPackageTemperatureReading(reading) ||
            emitsEffectiveClock && IsCpuEffectiveClockReading(reading) ||
            emitsVcore && IsCpuVcoreReading(reading);
    }

    private static bool IsPositiveFiniteMetric(double value)
    {
        return value > 0 && double.IsFinite(value);
    }

    private static bool IsPositiveFiniteMetric(double? value)
    {
        return value is double metricValue && IsPositiveFiniteMetric(metricValue);
    }

    private static bool IsNonNegativeFiniteMetric(double? value)
    {
        return value is >= 0 && double.IsFinite(value.Value);
    }

    private static unsafe AmdRyzenMasterSnapshot CreateSnapshot(CPUParameters parameters)
    {
        var cpuCoreSnapshots = CreateCoreSnapshots(parameters.FrequencyData);

        return new AmdRyzenMasterSnapshot(
            PptWatts: IsPositiveFiniteMetric(parameters.fPPTValue) ? parameters.fPPTValue : 0,
            CpuPackageTemperatureCelsius: IsPositiveFiniteMetric(parameters.Temperature) ? parameters.Temperature : null,
            CpuEffectiveClockMhz: TryGetAverageEffectiveClock(cpuCoreSnapshots),
            CpuVcoreVolts: IsPositiveFiniteMetric(parameters.AverageCoreVoltage) ? parameters.AverageCoreVoltage : null,
            CpuCoreSnapshots: cpuCoreSnapshots,
            Limits: new AmdRyzenMasterLimits(
                PptLimitWatts: parameters.fPPTLimit,
                TdcAmps: parameters.TdcValueVdd,
                TdcLimitAmps: parameters.TdcLimitVdd,
                EdcAmps: parameters.EdcValueVdd,
                EdcLimitAmps: parameters.EdcLimitVdd,
                TemperatureLimitCelsius: parameters.ChtcLimit,
                MaxClockMhz: parameters.CclkFmax));
    }

    private static bool HasAnyMetric(AmdRyzenMasterSnapshot snapshot)
    {
        return IsPositiveFiniteMetric(snapshot.PptWatts) ||
            IsPositiveFiniteMetric(snapshot.CpuPackageTemperatureCelsius) ||
            IsPositiveFiniteMetric(snapshot.CpuEffectiveClockMhz) ||
            IsPositiveFiniteMetric(snapshot.CpuVcoreVolts) ||
            snapshot.CpuCoreSnapshots is { Count: > 0 };
    }

    private static IEnumerable<MetricSample> CreatePerCoreSamples(IReadOnlyList<AmdRyzenMasterCoreSnapshot> cpuCoreSnapshots)
    {
        foreach (var coreSnapshot in cpuCoreSnapshots)
        {
            if (IsPositiveFiniteMetric(coreSnapshot.CurrentFrequencyMhz))
            {
                yield return new MetricSample(
                    CpuCoreMetricMapper.BuildKey(coreSnapshot.CoreIndex, "clock"),
                    coreSnapshot.CurrentFrequencyMhz!.Value,
                    "MHz",
                    MetricQualityFlags.Valid);
            }

            // 休眠核心的有效频率和活跃占比就是 0，需要照常上报。
            if (IsNonNegativeFiniteMetric(coreSnapshot.EffectiveFrequencyMhz))
            {
                yield return new MetricSample(
                    CpuCoreMetricMapper.BuildKey(coreSnapshot.CoreIndex, "effective_clock"),
                    coreSnapshot.EffectiveFrequencyMhz!.Value,
                    "MHz",
                    MetricQualityFlags.Valid);
            }

            if (IsNonNegativeFiniteMetric(coreSnapshot.C0ResidencyPercent))
            {
                yield return new MetricSample(
                    CpuCoreMetricMapper.BuildKey(coreSnapshot.CoreIndex, "c0_residency"),
                    coreSnapshot.C0ResidencyPercent!.Value,
                    "Percent",
                    MetricQualityFlags.Valid);
            }

            if (IsPositiveFiniteMetric(coreSnapshot.TemperatureCelsius))
            {
                yield return new MetricSample(
                    CpuCoreMetricMapper.BuildKey(coreSnapshot.CoreIndex, "temp"),
                    coreSnapshot.TemperatureCelsius!.Value,
                    "C",
                    MetricQualityFlags.Valid);
            }
        }
    }

    private static unsafe IReadOnlyList<AmdRyzenMasterCoreSnapshot> CreateCoreSnapshots(EffectiveFreqData frequencyData)
    {
        if (frequencyData.Length == 0)
        {
            return [];
        }

        var coreSnapshots = new List<AmdRyzenMasterCoreSnapshot>();
        for (var index = 0; index < frequencyData.Length; index++)
        {
            var currentFrequency = TryReadFrequencyValue(frequencyData.CurrentFrequency, frequencyData.Length, index);
            var effectiveFrequency = TryReadFrequencyValue(frequencyData.EffectiveFrequency, frequencyData.Length, index);
            var c0Residency = TryReadFrequencyValue(frequencyData.C0Residency, frequencyData.Length, index);
            var temperature = TryReadFrequencyValue(frequencyData.CurrentTemperature, frequencyData.Length, index);

            if (!IsPositiveFiniteMetric(currentFrequency) &&
                !IsPositiveFiniteMetric(effectiveFrequency) &&
                !IsPositiveFiniteMetric(c0Residency) &&
                !IsPositiveFiniteMetric(temperature))
            {
                continue;
            }

            coreSnapshots.Add(new AmdRyzenMasterCoreSnapshot(
                CoreIndex: index,
                CurrentFrequencyMhz: currentFrequency,
                EffectiveFrequencyMhz: effectiveFrequency,
                C0ResidencyPercent: c0Residency,
                TemperatureCelsius: temperature));
        }

        return coreSnapshots;
    }

    private static unsafe double? TryReadFrequencyValue(double* values, uint length, int index)
    {
        if (values is null || index < 0 || index >= length)
        {
            return null;
        }

        var value = values[index];
        return IsNonNegativeFiniteMetric(value) ? value : null;
    }

    private static double? TryGetAverageEffectiveClock(IReadOnlyList<AmdRyzenMasterCoreSnapshot> cpuCoreSnapshots)
    {
        double total = 0;
        var count = 0;

        foreach (var coreSnapshot in cpuCoreSnapshots)
        {
            if (!IsNonNegativeFiniteMetric(coreSnapshot.EffectiveFrequencyMhz))
            {
                continue;
            }

            total += coreSnapshot.EffectiveFrequencyMhz!.Value;
            count++;
        }

        return count > 0 ? total / count : null;
    }

    /// <summary>
    /// 初始化 SDK 很慢，因此在多次采样之间复用同一个会话；读取失败时关闭会话，下次重新初始化。
    /// </summary>
    private sealed class RuntimeAmdRyzenMasterSdkAccessor : IAmdRyzenMasterAccessor, IDisposable
    {
        private static readonly TimeSpan InitializationRetryDelay = TimeSpan.FromSeconds(30);

        private nint _libraryHandle;
        private nint _platform;
        private nint _cpu;
        private long? _lastFailedInitialization;

        public bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot)
        {
            currentSnapshot = default;
            return OperatingSystem.IsWindows() &&
                EnsureSession() &&
                TryReadFromSession(out currentSnapshot);
        }

        public void Dispose()
        {
            CloseSession();
        }

        [SupportedOSPlatform("windows")]
        private bool EnsureSession()
        {
            if (_cpu != nint.Zero)
            {
                return true;
            }

            if (_lastFailedInitialization is long failedAt &&
                System.Diagnostics.Stopwatch.GetElapsedTime(failedAt) < InitializationRetryDelay)
            {
                return false;
            }

            if (TryOpenSession())
            {
                _lastFailedInitialization = null;
                return true;
            }

            CloseSession();
            _lastFailedInitialization = System.Diagnostics.Stopwatch.GetTimestamp();
            return false;
        }

        [SupportedOSPlatform("windows")]
        private unsafe bool TryOpenSession()
        {
            var platformLibraryPath = ResolvePlatformLibraryPath();
            if (string.IsNullOrWhiteSpace(platformLibraryPath))
            {
                Debug("Ryzen Master SDK Platform.dll not found.");
                return false;
            }

            try
            {
                _libraryHandle = NativeLibrary.Load(platformLibraryPath);
                var getPlatformExport = NativeLibrary.GetExport(_libraryHandle, "GetPlatform");
                var getPlatform = (delegate* unmanaged[Stdcall]<IPlatform*>)getPlatformExport;
                var platform = getPlatform();
                if (platform is null || platform->Vtbl is null)
                {
                    Debug("Ryzen Master GetPlatform returned null.");
                    return false;
                }

                if (platform->Vtbl->Init(platform, null, 0) == 0)
                {
                    Debug("Ryzen Master platform init failed.");
                    return false;
                }

                _platform = (nint)platform;
                var deviceManager = platform->Vtbl->GetIDeviceManager(platform);
                if (deviceManager is null || deviceManager->Vtbl is null)
                {
                    Debug("Ryzen Master device manager unavailable.");
                    return false;
                }

                var cpu = (ICPUEx*)deviceManager->Vtbl->GetDeviceByType(deviceManager, 0, 0);
                if (cpu is null || cpu->Vtbl is null)
                {
                    Debug("Ryzen Master CPU device unavailable.");
                    return false;
                }

                _cpu = (nint)cpu;
                return true;
            }
            catch (DllNotFoundException)
            {
                Debug("Ryzen Master Platform.dll not found while loading.");
                return false;
            }
            catch (EntryPointNotFoundException)
            {
                Debug("Ryzen Master GetPlatform export not found.");
                return false;
            }
            catch (BadImageFormatException)
            {
                Debug("Ryzen Master Platform.dll has unexpected architecture.");
                return false;
            }
        }

        private unsafe bool TryReadFromSession(out AmdRyzenMasterSnapshot currentSnapshot)
        {
            currentSnapshot = default;
            var cpu = (ICPUEx*)_cpu;
            CPUParameters parameters = default;
            var result = cpu->Vtbl->GetCPUParameters(cpu, &parameters);
            if (result != 0)
            {
                Debug($"Ryzen Master GetCPUParameters failed with result {result}.");
                CloseSession();
                return false;
            }

            var snapshot = CreateSnapshot(parameters);
            if (!HasAnyMetric(snapshot))
            {
                Debug("Ryzen Master reported no usable CPU metrics.");
                CloseSession();
                return false;
            }

            currentSnapshot = snapshot;
            return true;
        }

        private unsafe void CloseSession()
        {
            _cpu = nint.Zero;

            if (_platform != nint.Zero)
            {
                var platform = (IPlatform*)_platform;
                _platform = nint.Zero;
                platform->Vtbl->UnInit(platform);
            }

            if (_libraryHandle != nint.Zero)
            {
                NativeLibrary.Free(_libraryHandle);
                _libraryHandle = nint.Zero;
            }
        }

        [SupportedOSPlatform("windows")]
        private static string? ResolvePlatformLibraryPath()
        {
            var configuredPlatformLibraryPath = Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_PLATFORM_DLL_PATH");
            if (!string.IsNullOrWhiteSpace(configuredPlatformLibraryPath) && File.Exists(configuredPlatformLibraryPath))
            {
                return configuredPlatformLibraryPath;
            }

            var searchRoots = AmdRyzenMasterSdkLocator.BuildSearchRoots(
                Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_SDK_ROOT"),
                Environment.GetEnvironmentVariable("AMDRMMONITORSDKPATH"),
                ResolveRegistryInstallationPath());

            return AmdRyzenMasterSdkLocator.TryFindPlatformLibrary(searchRoots, out var platformLibraryPath)
                ? platformLibraryPath
                : null;
        }

        [SupportedOSPlatform("windows")]
        private static string? ResolveRegistryInstallationPath()
        {
            return Registry.GetValue(
                @"HKEY_LOCAL_MACHINE\SOFTWARE\AMD\RyzenMasterMonitoringSDK",
                "InstallationPath",
                null) as string;
        }
    }

    private sealed class RuntimeAmdRyzenMasterCsvAccessor : IAmdRyzenMasterAccessor
    {
        public bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot)
        {
            currentSnapshot = default;
            if (!OperatingSystem.IsWindows())
            {
                return false;
            }

            var configuredCsvPath = ResolveCsvPath();
            if (!string.IsNullOrWhiteSpace(configuredCsvPath) &&
                TryReadLatestSnapshot(configuredCsvPath, out var configuredSnapshot))
            {
                currentSnapshot = configuredSnapshot;
                return true;
            }

            var csvRoot = ResolveCsvRoot();
            var sampleAppPath = ResolveSampleAppPath();
            var executablePath = ResolveExecutablePath();
            var searchRoots = AmdRyzenMasterCsvLocator.BuildSearchRoots(
                csvRoot,
                sampleAppPath ?? executablePath,
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                Environment.GetFolderPath(Environment.SpecialFolder.UserProfile));

            var csvRoots = ResolveCsvSearchRoots(searchRoots, sampleAppPath);
            if (!AmdRyzenMasterCsvLocator.TryFindNewestCsv(csvRoots, out var newestCsv))
            {
                return false;
            }

            if (!TryReadLatestSnapshot(newestCsv, out var snapshot))
            {
                return false;
            }

            currentSnapshot = snapshot;
            return true;
        }

        private static IReadOnlyList<string> ResolveCsvSearchRoots(
            IReadOnlyList<string> searchRoots,
            string? sampleAppPath)
        {
            if (!string.IsNullOrWhiteSpace(sampleAppPath))
            {
                var sampleAppDirectory = Path.GetDirectoryName(sampleAppPath);
                if (!string.IsNullOrWhiteSpace(sampleAppDirectory))
                {
                    return [sampleAppDirectory];
                }
            }

            if (AmdRyzenMasterCsvLocator.TryFindSampleAppDirectory(searchRoots, out var sampleAppDirectoryFromRoots))
            {
                return [sampleAppDirectoryFromRoots];
            }

            return [];
        }

        private static string? ResolveCsvPath()
        {
            var configuredCsvPath = Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_CSV_PATH");
            if (!string.IsNullOrWhiteSpace(configuredCsvPath) && File.Exists(configuredCsvPath))
            {
                return configuredCsvPath;
            }

            return null;
        }

        private static string? ResolveCsvRoot()
        {
            var configuredRoot = Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_CSV_ROOT");
            if (!string.IsNullOrWhiteSpace(configuredRoot) && Directory.Exists(configuredRoot))
            {
                return configuredRoot;
            }

            configuredRoot = Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_SDK_ROOT");
            if (!string.IsNullOrWhiteSpace(configuredRoot) && Directory.Exists(configuredRoot))
            {
                return configuredRoot;
            }

            return null;
        }

        private static string? ResolveSampleAppPath()
        {
            var configuredSampleAppPath = Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_SAMPLE_APP_PATH");
            if (!string.IsNullOrWhiteSpace(configuredSampleAppPath) && File.Exists(configuredSampleAppPath))
            {
                return configuredSampleAppPath;
            }

            return null;
        }

        private static string? ResolveExecutablePath()
        {
            var configuredExecutablePath = Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_EXE_PATH");
            if (!string.IsNullOrWhiteSpace(configuredExecutablePath) && File.Exists(configuredExecutablePath))
            {
                return configuredExecutablePath;
            }

            var defaultExecutablePath = Path.Combine(@"C:\Packages", "AMDRyzenMasterMonitoringSDK.exe");
            if (File.Exists(defaultExecutablePath))
            {
                return defaultExecutablePath;
            }

            return null;
        }

        private static bool TryReadLatestSnapshot(string csvPath, out AmdRyzenMasterSnapshot snapshot)
        {
            snapshot = default;

            string[] lines;
            using (var stream = new FileStream(csvPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
            using (var reader = new StreamReader(stream))
            {
                lines = reader.ReadToEnd()
                    .Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            }

            if (lines.Length < 2)
            {
                return false;
            }

            var headers = SplitCsvLine(lines[0]);
            var values = SplitCsvLine(lines[^1]);
            if (headers.Length == 0 || headers.Length != values.Length)
            {
                return false;
            }

            snapshot = new AmdRyzenMasterSnapshot(
                PptWatts: TryReadCsvScalar(headers, values, header =>
                    header.Contains("PPT Current Value", StringComparison.OrdinalIgnoreCase)) ?? 0,
                CpuPackageTemperatureCelsius: TryReadCsvScalar(headers, values, header =>
                    string.Equals(NormalizeHeader(header), "Current Temperature (Celsius)", StringComparison.OrdinalIgnoreCase)),
                CpuEffectiveClockMhz: TryReadCsvAverage(headers, values, header =>
                    NormalizeHeader(header).Contains("EffectiveFrequency (MHz)", StringComparison.OrdinalIgnoreCase)),
                CpuVcoreVolts: TryReadCsvScalar(headers, values, header =>
                    string.Equals(NormalizeHeader(header), "Average Core Voltage (V)", StringComparison.OrdinalIgnoreCase)));

            return HasAnyMetric(snapshot);
        }

        private static double? TryReadCsvScalar(string[] headers, string[] values, Func<string, bool> headerMatcher)
        {
            var index = Array.FindIndex(headers, header => headerMatcher(header));
            if (index < 0)
            {
                return null;
            }

            return TryParsePositiveFiniteDouble(values[index], out var parsedValue) ? parsedValue : null;
        }

        private static double? TryReadCsvAverage(string[] headers, string[] values, Func<string, bool> headerMatcher)
        {
            double total = 0;
            var count = 0;

            for (var index = 0; index < headers.Length; index++)
            {
                if (!headerMatcher(headers[index]) || !TryParsePositiveFiniteDouble(values[index], out var parsedValue))
                {
                    continue;
                }

                total += parsedValue;
                count++;
            }

            return count > 0 ? total / count : null;
        }

        private static bool TryParsePositiveFiniteDouble(string rawValue, out double parsedValue)
        {
            return double.TryParse(rawValue, NumberStyles.Float | NumberStyles.AllowThousands, CultureInfo.InvariantCulture, out parsedValue) &&
                IsPositiveFiniteMetric(parsedValue);
        }

        private static string NormalizeHeader(string header)
        {
            return string.Join(' ', header
                .Split([' ', '\t'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries));
        }

        private static string[] SplitCsvLine(string line)
        {
            var fields = new List<string>();
            var builder = new System.Text.StringBuilder();
            var inQuotes = false;

            foreach (var character in line)
            {
                switch (character)
                {
                    case '"':
                        inQuotes = !inQuotes;
                        break;
                    case ',' when !inQuotes:
                        fields.Add(builder.ToString().Trim());
                        builder.Clear();
                        break;
                    default:
                        builder.Append(character);
                        break;
                }
            }

            fields.Add(builder.ToString().Trim());
            return fields.ToArray();
        }
    }

    private static void Debug(string message)
    {
        if (DebugEnabled)
        {
            Console.Error.WriteLine($"[AmdRyzenMasterPowerMetricProvider] {message}");
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IPlatform
    {
        public IPlatformVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IPlatformVtbl
    {
        public delegate* unmanaged[Stdcall]<IPlatform*, sbyte*, byte, byte> Init;
        public delegate* unmanaged[Stdcall]<IPlatform*, byte> UnInit;
        public delegate* unmanaged[Stdcall]<IPlatform*, IDeviceManager*> GetIDeviceManager;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IDeviceManager
    {
        public IDeviceManagerVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IDeviceManagerVtbl
    {
        public delegate* unmanaged[Stdcall]<IDeviceManager*, sbyte*, byte, byte> Init;
        public delegate* unmanaged[Stdcall]<IDeviceManager*, byte> UnInit;
        public delegate* unmanaged[Stdcall]<IDeviceManager*, int, uint, void*> GetDeviceByType;
        public delegate* unmanaged[Stdcall]<IDeviceManager*, uint, void*> GetDeviceByIndex;
        public delegate* unmanaged[Stdcall]<IDeviceManager*, int, uint> GetDeviceCountByType;
        public delegate* unmanaged[Stdcall]<IDeviceManager*, char*, uint> GetDeviceCountByClassName;
        public delegate* unmanaged[Stdcall]<IDeviceManager*, uint> GetTotalDeviceCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct ICPUEx
    {
        public ICPUExVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct ICPUExVtbl
    {
        public delegate* unmanaged[Stdcall]<ICPUEx*, ulong, byte> Init;
        public delegate* unmanaged[Stdcall]<ICPUEx*, byte> UnInit;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*> GetName;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*> GetDescription;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*> GetVendor;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*> GetRole;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*> GetClassName;
        public delegate* unmanaged[Stdcall]<ICPUEx*, int> GetDeviceType;
        public delegate* unmanaged[Stdcall]<ICPUEx*, uint> GetIndex;
        public nint Destroy;
        public delegate* unmanaged[Stdcall]<ICPUEx*, CACHE_INFO*, int> GetL1DataCache;
        public delegate* unmanaged[Stdcall]<ICPUEx*, CACHE_INFO*, int> GetL1InstructionCache;
        public delegate* unmanaged[Stdcall]<ICPUEx*, CACHE_INFO*, int> GetL2Cache;
        public delegate* unmanaged[Stdcall]<ICPUEx*, CACHE_INFO*, int> GetL3Cache;
        public delegate* unmanaged[Stdcall]<ICPUEx*, uint*, int> GetCoreCount;
        public delegate* unmanaged[Stdcall]<ICPUEx*, uint*, int> GetCorePark;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*> GetPackage;
        public delegate* unmanaged[Stdcall]<ICPUEx*, CPUParameters*, int> GetCPUParameters;
        public delegate* unmanaged[Stdcall]<ICPUEx*, ushort*, int> GetChipsetName;
        public delegate* unmanaged[Stdcall]<ICPUEx*, uint*, int> GetFamily;
        public delegate* unmanaged[Stdcall]<ICPUEx*, uint*, int> GetStepping;
        public delegate* unmanaged[Stdcall]<ICPUEx*, uint*, int> GetModel;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CACHE_INFO
    {
        public double Size;
        public double Associativity;
        public double Lines;
        public double LineSize;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct EffectiveFreqData
    {
        public uint Length;
        public double* EffectiveFrequency;
        public double* C0Residency;
        public double* CurrentFrequency;
        public double* CurrentTemperature;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct CPUParameters
    {
        public uint Mode;
        public EffectiveFreqData FrequencyData;
        public double PeakCoreVoltage;
        public double PeakCoreVoltage1;
        public double SocVoltage;
        public double Temperature;
        public double AverageCoreVoltage;
        public double AverageCoreVoltage1;
        public double PeakSpeed;
        public float fPPTLimit;
        public float fPPTValue;
        public float TdcLimitVdd;
        public float TdcValueVdd;
        public float TdcValueVdd1;
        public float EdcLimitVdd;
        public float EdcValueVdd;
        public float EdcValueVdd1;
        public float ChtcLimit;
        public float FclkP0Frequency;
        public float CclkFmax;
        public float TdcLimitSoc;
        public float TdcValueSoc;
        public float EdcLimitSoc;
        public float EdcValueSoc;
        public float fVDDCR_VDD_Power;
        public float fVDDCR_SOC_Power;
        public float TdcLimitCcd;
        public float TdcValueCcd;
        public float EdcLimitCcd;
        public float EdcValueCcd;
    }
}

public interface IAmdRyzenMasterAccessor
{
    bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot);
}

public readonly record struct AmdRyzenMasterSnapshot(
    double PptWatts = 0,
    double? CpuPackageTemperatureCelsius = null,
    double? CpuEffectiveClockMhz = null,
    double? CpuVcoreVolts = null,
    IReadOnlyList<AmdRyzenMasterCoreSnapshot>? CpuCoreSnapshots = null,
    AmdRyzenMasterLimits Limits = default);

/// <summary>当前生效的功耗、电流、温度和频率上限；0 表示读不到。</summary>
public readonly record struct AmdRyzenMasterLimits(
    double PptLimitWatts = 0,
    double TdcAmps = 0,
    double TdcLimitAmps = 0,
    double EdcAmps = 0,
    double EdcLimitAmps = 0,
    double TemperatureLimitCelsius = 0,
    double MaxClockMhz = 0);

public readonly record struct AmdRyzenMasterCoreSnapshot(
    int CoreIndex,
    double? CurrentFrequencyMhz = null,
    double? EffectiveFrequencyMhz = null,
    double? C0ResidencyPercent = null,
    double? TemperatureCelsius = null);
