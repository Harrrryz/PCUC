using PCUCHardwareProbe.Models;
using System.Runtime.InteropServices;

namespace PCUCHardwareProbe.Services;

public sealed class AmdAdlxPowerMetricProvider(IAmdAdlxAccessor? accessor = null) : IPowerMetricProvider
{
    private readonly IAmdAdlxAccessor _accessor = accessor ?? new RuntimeAmdAdlxAccessor();
    private static bool DebugEnabled =>
        string.Equals(Environment.GetEnvironmentVariable("PCUC_DEBUG_POWER"), "1", StringComparison.Ordinal);

    public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
    {
        if (DebugEnabled)
        {
            foreach (var reading in readings.Where(reading => string.Equals(reading.SensorType, "Power", StringComparison.OrdinalIgnoreCase) ||
                reading.HardwareType.StartsWith("Gpu", StringComparison.OrdinalIgnoreCase)))
            {
                Console.Error.WriteLine(
                    $"[AmdAdlxPowerMetricProvider] input hardware_type={reading.HardwareType} hardware_name={reading.HardwareName} sensor_type={reading.SensorType} sensor_name={reading.SensorName} value={reading.Value}");
            }
        }

        if (!ContainsAmdGpu(readings) || !_accessor.TryReadCurrentSnapshot(out var snapshot))
        {
            yield break;
        }

        foreach (var reading in readings.Where(IsGpuPowerReading))
        {
            yield return new PowerMetricResult(reading, null);
        }

        if (snapshot.GpuPowerWatts > 0 && double.IsFinite(snapshot.GpuPowerWatts))
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("gpu.package.power", snapshot.GpuPowerWatts, "W", MetricQualityFlags.Valid));
        }

        if (snapshot.TotalBoardPowerWatts > 0 && double.IsFinite(snapshot.TotalBoardPowerWatts))
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("gpu.board.power", snapshot.TotalBoardPowerWatts, "W", MetricQualityFlags.Valid));
        }
    }

    private static bool ContainsAmdGpu(IEnumerable<SensorReading> readings)
    {
        return readings.Any(reading =>
            reading.HardwareType.StartsWith("GpuAmd", StringComparison.OrdinalIgnoreCase) ||
            (reading.HardwareType.StartsWith("Gpu", StringComparison.OrdinalIgnoreCase) &&
             reading.HardwareName.Contains("AMD", StringComparison.OrdinalIgnoreCase)));
    }

    private static bool IsGpuPowerReading(SensorReading reading)
    {
        if (!reading.HardwareType.StartsWith("Gpu", StringComparison.OrdinalIgnoreCase) ||
            !string.Equals(reading.SensorType, "Power", StringComparison.OrdinalIgnoreCase))
        {
            return false;
        }

        return string.Equals(reading.SensorName, "GPU Package", StringComparison.OrdinalIgnoreCase) ||
            string.Equals(reading.SensorName, "GPU Total Board Power", StringComparison.OrdinalIgnoreCase) ||
            string.Equals(reading.SensorName, "GPU Board Power", StringComparison.OrdinalIgnoreCase);
    }

    private sealed class RuntimeAmdAdlxAccessor : IAmdAdlxAccessor
    {
        public bool TryReadCurrentSnapshot(out AmdAdlxSnapshot currentSnapshot)
        {
            currentSnapshot = default;
            if (!OperatingSystem.IsWindows())
            {
                return false;
            }

            unsafe
            {
                IADLXSystem* system = null;
                IADLXGPUList* gpus = null;
                IADLXGPU* gpu = null;
                IADLXPerformanceMonitoringServices* perfServices = null;
                IADLXGPUMetricsSupport* supportedMetrics = null;
                IADLXGPUMetrics* metrics = null;
                var initialized = false;

                try
                {
                    if (!TryInitialize(&system))
                    {
                        Debug("ADLX initialize failed.");
                        return false;
                    }

                    initialized = true;

                    if (system is null ||
                        !IsSuccess(system->Vtbl->GetGPUs(system, &gpus)) ||
                        gpus is null ||
                        gpus->Vtbl->Empty(gpus) != 0)
                    {
                        Debug("ADLX GetGPUs failed or GPU list empty.");
                        return false;
                    }

                    if (!IsSuccess(gpus->Vtbl->At_GPUList(gpus, gpus->Vtbl->Begin(gpus), &gpu)) || gpu is null)
                    {
                        Debug("ADLX failed to select first GPU.");
                        return false;
                    }

                    if (!IsSuccess(system->Vtbl->GetPerformanceMonitoringServices(system, &perfServices)) || perfServices is null)
                    {
                        Debug("ADLX GetPerformanceMonitoringServices failed.");
                        return false;
                    }

                    if (!IsSuccess(perfServices->Vtbl->GetSupportedGPUMetrics(perfServices, gpu, &supportedMetrics)) || supportedMetrics is null)
                    {
                        Debug("ADLX GetSupportedGPUMetrics failed.");
                        return false;
                    }

                    if (!IsSuccess(perfServices->Vtbl->GetCurrentGPUMetrics(perfServices, gpu, &metrics)) || metrics is null)
                    {
                        Debug("ADLX GetCurrentGPUMetrics failed.");
                        return false;
                    }

                    double gpuPower = 0;
                    double totalBoardPower = 0;
                    byte gpuPowerSupported = 0;
                    byte totalBoardPowerSupported = 0;

                    var hasGpuPower = IsSuccess(supportedMetrics->Vtbl->IsSupportedGPUPower(supportedMetrics, &gpuPowerSupported)) &&
                        gpuPowerSupported != 0 &&
                        IsSuccess(metrics->Vtbl->GPUPower(metrics, &gpuPower)) &&
                        gpuPower > 0 &&
                        double.IsFinite(gpuPower);

                    var hasBoardPower = IsSuccess(supportedMetrics->Vtbl->IsSupportedGPUTotalBoardPower(supportedMetrics, &totalBoardPowerSupported)) &&
                        totalBoardPowerSupported != 0 &&
                        IsSuccess(metrics->Vtbl->GPUTotalBoardPower(metrics, &totalBoardPower)) &&
                        totalBoardPower > 0 &&
                        double.IsFinite(totalBoardPower);

                    if (!hasGpuPower && !hasBoardPower)
                    {
                        Debug("ADLX reported no supported GPU power metrics.");
                        return false;
                    }

                    currentSnapshot = new AmdAdlxSnapshot(
                        hasGpuPower ? gpuPower : 0,
                        hasBoardPower ? totalBoardPower : 0);
                    return true;
                }
                catch (DllNotFoundException)
                {
                    Debug("ADLX DLL not found.");
                    return false;
                }
                catch (EntryPointNotFoundException)
                {
                    Debug("ADLX entry point not found.");
                    return false;
                }
                catch (BadImageFormatException)
                {
                    Debug("ADLX bad image format.");
                    return false;
                }
                finally
                {
                    if (metrics is not null)
                    {
                        metrics->Vtbl->Release(metrics);
                    }

                    if (supportedMetrics is not null)
                    {
                        supportedMetrics->Vtbl->Release(supportedMetrics);
                    }

                    if (perfServices is not null)
                    {
                        perfServices->Vtbl->Release(perfServices);
                    }

                    if (gpu is not null)
                    {
                        gpu->Vtbl->Release(gpu);
                    }

                    if (gpus is not null)
                    {
                        gpus->Vtbl->Release(gpus);
                    }

                    if (initialized)
                    {
                        ADLXTerminate();
                    }
                }
            }
        }

        private static unsafe bool TryInitialize(IADLXSystem** system)
        {
            ulong version = 0;
            if (!IsSuccess(ADLXQueryFullVersion(&version)))
            {
                Debug("ADLXQueryFullVersion failed.");
                return false;
            }

            var initResult = ADLXInitialize(version, system);
            if (IsSuccess(initResult) && *system is not null)
            {
                return true;
            }

            Debug($"ADLXInitialize failed with result {initResult}, trying incompatible driver.");

            initResult = ADLXInitializeWithIncompatibleDriver(version, system);
            if (!IsSuccess(initResult) || *system is null)
            {
                Debug($"ADLXInitializeWithIncompatibleDriver failed with result {initResult}.");
            }

            return IsSuccess(initResult) && *system is not null;
        }

        private static bool IsSuccess(int result)
        {
            return result is 0 or 1;
        }

        private static void Debug(string message)
        {
            if (DebugEnabled)
            {
                Console.Error.WriteLine($"[AmdAdlxPowerMetricProvider] {message}");
            }
        }
    }

    private const string AdlxLibraryName = "amdadlx64";

    [DllImport(AdlxLibraryName, EntryPoint = "ADLXQueryFullVersion", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe int ADLXQueryFullVersion(ulong* fullVersion);

    [DllImport(AdlxLibraryName, EntryPoint = "ADLXInitialize", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe int ADLXInitialize(ulong version, IADLXSystem** system);

    [DllImport(AdlxLibraryName, EntryPoint = "ADLXInitializeWithIncompatibleDriver", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe int ADLXInitializeWithIncompatibleDriver(ulong version, IADLXSystem** system);

    [DllImport(AdlxLibraryName, EntryPoint = "ADLXTerminate", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern int ADLXTerminate();

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXSystem
    {
        public IADLXSystemVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXSystemVtbl
    {
        public nint GetHybridGraphicsType;
        public delegate* unmanaged[Stdcall]<IADLXSystem*, IADLXGPUList**, int> GetGPUs;
        public nint QueryInterface;
        public nint GetDisplaysServices;
        public nint GetDesktopsServices;
        public nint GetGPUsChangedHandling;
        public nint EnableLog;
        public nint Get3DSettingsServices;
        public nint GetGPUTuningServices;
        public delegate* unmanaged[Stdcall]<IADLXSystem*, IADLXPerformanceMonitoringServices**, int> GetPerformanceMonitoringServices;
        public nint TotalSystemRAM;
        public nint GetI2C;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUList
    {
        public IADLXGPUListVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUListVtbl
    {
        public delegate* unmanaged[Stdcall]<IADLXGPUList*, int> Acquire;
        public delegate* unmanaged[Stdcall]<IADLXGPUList*, int> Release;
        public nint QueryInterface;
        public delegate* unmanaged[Stdcall]<IADLXGPUList*, uint> Size;
        public delegate* unmanaged[Stdcall]<IADLXGPUList*, byte> Empty;
        public delegate* unmanaged[Stdcall]<IADLXGPUList*, uint> Begin;
        public nint End;
        public nint At;
        public nint Clear;
        public nint RemoveBack;
        public nint AddBack;
        public delegate* unmanaged[Stdcall]<IADLXGPUList*, uint, IADLXGPU**, int> At_GPUList;
        public nint AddBack_GPUList;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPU
    {
        public IADLXGPUVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUVtbl
    {
        public delegate* unmanaged[Stdcall]<IADLXGPU*, int> Acquire;
        public delegate* unmanaged[Stdcall]<IADLXGPU*, int> Release;
        public nint QueryInterface;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXPerformanceMonitoringServices
    {
        public IADLXPerformanceMonitoringServicesVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXPerformanceMonitoringServicesVtbl
    {
        public delegate* unmanaged[Stdcall]<IADLXPerformanceMonitoringServices*, int> Acquire;
        public delegate* unmanaged[Stdcall]<IADLXPerformanceMonitoringServices*, int> Release;
        public nint QueryInterface;
        public nint GetSamplingIntervalRange;
        public nint SetSamplingInterval;
        public nint GetSamplingInterval;
        public nint GetMaxPerformanceMetricsHistorySizeRange;
        public nint SetMaxPerformanceMetricsHistorySize;
        public nint GetMaxPerformanceMetricsHistorySize;
        public nint ClearPerformanceMetricsHistory;
        public nint GetCurrentPerformanceMetricsHistorySize;
        public nint StartPerformanceMetricsTracking;
        public nint StopPerformanceMetricsTracking;
        public nint GetAllMetricsHistory;
        public nint GetGPUMetricsHistory;
        public nint GetSystemMetricsHistory;
        public nint GetFPSHistory;
        public nint GetCurrentAllMetrics;
        public delegate* unmanaged[Stdcall]<IADLXPerformanceMonitoringServices*, IADLXGPU*, IADLXGPUMetrics**, int> GetCurrentGPUMetrics;
        public nint GetCurrentSystemMetrics;
        public nint GetCurrentFPS;
        public delegate* unmanaged[Stdcall]<IADLXPerformanceMonitoringServices*, IADLXGPU*, IADLXGPUMetricsSupport**, int> GetSupportedGPUMetrics;
        public nint GetSupportedSystemMetrics;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUMetricsSupport
    {
        public IADLXGPUMetricsSupportVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUMetricsSupportVtbl
    {
        public delegate* unmanaged[Stdcall]<IADLXGPUMetricsSupport*, int> Acquire;
        public delegate* unmanaged[Stdcall]<IADLXGPUMetricsSupport*, int> Release;
        public nint QueryInterface;
        public nint IsSupportedGPUUsage;
        public nint IsSupportedGPUClockSpeed;
        public nint IsSupportedGPUVRAMClockSpeed;
        public nint IsSupportedGPUTemperature;
        public nint IsSupportedGPUHotspotTemperature;
        public delegate* unmanaged[Stdcall]<IADLXGPUMetricsSupport*, byte*, int> IsSupportedGPUPower;
        public delegate* unmanaged[Stdcall]<IADLXGPUMetricsSupport*, byte*, int> IsSupportedGPUTotalBoardPower;
        public nint IsSupportedGPUFanSpeed;
        public nint IsSupportedGPUVRAM;
        public nint IsSupportedGPUVoltage;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUMetrics
    {
        public IADLXGPUMetricsVtbl* Vtbl;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct IADLXGPUMetricsVtbl
    {
        public delegate* unmanaged[Stdcall]<IADLXGPUMetrics*, int> Acquire;
        public delegate* unmanaged[Stdcall]<IADLXGPUMetrics*, int> Release;
        public nint QueryInterface;
        public nint TimeStamp;
        public nint GPUUsage;
        public nint GPUClockSpeed;
        public nint GPUVRAMClockSpeed;
        public nint GPUTemperature;
        public nint GPUHotspotTemperature;
        public delegate* unmanaged[Stdcall]<IADLXGPUMetrics*, double*, int> GPUPower;
        public delegate* unmanaged[Stdcall]<IADLXGPUMetrics*, double*, int> GPUTotalBoardPower;
        public nint GPUFanSpeed;
        public nint GPUVRAM;
        public nint GPUVoltage;
        public nint GPUIntakeTemperature;
    }
}

public interface IAmdAdlxAccessor
{
    bool TryReadCurrentSnapshot(out AmdAdlxSnapshot currentSnapshot);
}

public readonly record struct AmdAdlxSnapshot(double GpuPowerWatts, double TotalBoardPowerWatts);
