using PCUCHardwareProbe.Models;
using System.Runtime.InteropServices;
using System.Text;

namespace PCUCHardwareProbe.Services;

public sealed class NvidiaNvmlPowerMetricProvider(INvidiaNvmlAccessor? accessor = null) : IPowerMetricProvider
{
    private readonly INvidiaNvmlAccessor _accessor = accessor ?? new RuntimeNvidiaNvmlAccessor();

    public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
    {
        if (!ContainsNvidiaGpu(readings) || !_accessor.TryReadCurrentSnapshot(out var snapshot))
        {
            yield break;
        }

        foreach (var reading in readings.Where(IsGpuPackagePowerReading))
        {
            yield return new PowerMetricResult(reading, null);
        }

        if (snapshot.PackagePowerWatts > 0 && double.IsFinite(snapshot.PackagePowerWatts))
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("gpu.package.power", snapshot.PackagePowerWatts, "W", MetricQualityFlags.Valid));
        }
    }

    private static bool ContainsNvidiaGpu(IEnumerable<SensorReading> readings)
    {
        return readings.Any(reading =>
            reading.HardwareType.StartsWith("GpuNvidia", StringComparison.OrdinalIgnoreCase) ||
            (reading.HardwareType.StartsWith("Gpu", StringComparison.OrdinalIgnoreCase) &&
             reading.HardwareName.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase)));
    }

    private static bool IsGpuPackagePowerReading(SensorReading reading)
    {
        return reading.HardwareType.StartsWith("Gpu", StringComparison.OrdinalIgnoreCase) &&
            string.Equals(reading.SensorType, "Power", StringComparison.OrdinalIgnoreCase) &&
            string.Equals(reading.SensorName, "GPU Package", StringComparison.OrdinalIgnoreCase);
    }

    private sealed class RuntimeNvidiaNvmlAccessor : INvidiaNvmlAccessor
    {
        private const string NvmlLibraryName = "nvml";

        public bool TryReadCurrentSnapshot(out NvidiaNvmlSnapshot currentSnapshot)
        {
            currentSnapshot = default;
            if (!OperatingSystem.IsWindows())
            {
                return false;
            }

            var initialized = false;

            try
            {
                if (NvmlInit_v2() != 0)
                {
                    return false;
                }

                initialized = true;

                if (NvmlDeviceGetCount_v2(out var deviceCount) != 0 || deviceCount == 0)
                {
                    return false;
                }

                for (uint index = 0; index < deviceCount; index++)
                {
                    if (NvmlDeviceGetHandleByIndex_v2(index, out var device) != 0)
                    {
                        continue;
                    }

                    if (!TryReadName(device, out var deviceName))
                    {
                        continue;
                    }

                    if (!deviceName.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase))
                    {
                        continue;
                    }

                    if (NvmlDeviceGetPowerUsage(device, out var milliwatts) != 0 || milliwatts == 0)
                    {
                        continue;
                    }

                    currentSnapshot = new NvidiaNvmlSnapshot(deviceName, milliwatts / 1000d);
                    return true;
                }

                return false;
            }
            catch (DllNotFoundException)
            {
                return false;
            }
            catch (EntryPointNotFoundException)
            {
                return false;
            }
            catch (BadImageFormatException)
            {
                return false;
            }
            finally
            {
                if (initialized)
                {
                    NvmlShutdown();
                }
            }
        }

        private static bool TryReadName(IntPtr device, out string name)
        {
            var buffer = new byte[96];
            if (NvmlDeviceGetName(device, buffer, (uint)buffer.Length) != 0)
            {
                name = string.Empty;
                return false;
            }

            var terminatorIndex = Array.IndexOf(buffer, (byte)0);
            if (terminatorIndex < 0)
            {
                terminatorIndex = buffer.Length;
            }

            name = Encoding.ASCII.GetString(buffer, 0, terminatorIndex);
            return !string.IsNullOrWhiteSpace(name);
        }

        [DllImport(NvmlLibraryName, EntryPoint = "nvmlInit_v2", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
        private static extern int NvmlInit_v2();

        [DllImport(NvmlLibraryName, EntryPoint = "nvmlShutdown", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
        private static extern int NvmlShutdown();

        [DllImport(NvmlLibraryName, EntryPoint = "nvmlDeviceGetCount_v2", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
        private static extern int NvmlDeviceGetCount_v2(out uint deviceCount);

        [DllImport(NvmlLibraryName, EntryPoint = "nvmlDeviceGetHandleByIndex_v2", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
        private static extern int NvmlDeviceGetHandleByIndex_v2(uint index, out IntPtr device);

        [DllImport(NvmlLibraryName, EntryPoint = "nvmlDeviceGetName", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
        private static extern int NvmlDeviceGetName(IntPtr device, byte[] name, uint length);

        [DllImport(NvmlLibraryName, EntryPoint = "nvmlDeviceGetPowerUsage", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
        private static extern int NvmlDeviceGetPowerUsage(IntPtr device, out uint milliwatts);
    }
}

public interface INvidiaNvmlAccessor
{
    bool TryReadCurrentSnapshot(out NvidiaNvmlSnapshot currentSnapshot);
}

public readonly record struct NvidiaNvmlSnapshot(string DeviceName, double PackagePowerWatts);
