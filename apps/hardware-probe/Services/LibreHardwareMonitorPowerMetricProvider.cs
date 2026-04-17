using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class LibreHardwareMonitorPowerMetricProvider : IPowerMetricProvider
{
    public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
    {
        foreach (var reading in readings)
        {
            if (!string.Equals(reading.SensorType, "Power", StringComparison.OrdinalIgnoreCase))
            {
                continue;
            }

            if (!TryMapMetric(reading, out var key))
            {
                continue;
            }

            yield return new PowerMetricResult(reading, TryCreatePowerSample(key, reading.Value));
        }
    }

    private static bool TryMapMetric(SensorReading reading, out string key)
    {
        if (IsCpuPackagePower(reading))
        {
            key = "cpu.package.power";
            return true;
        }

        if (string.Equals(reading.SensorName, "GPU Package", StringComparison.OrdinalIgnoreCase))
        {
            key = "gpu.package.power";
            return true;
        }

        if (string.Equals(reading.SensorName, "GPU Core", StringComparison.OrdinalIgnoreCase))
        {
            key = "gpu.core.power";
            return true;
        }

        if (string.Equals(reading.SensorName, "GPU Board Power", StringComparison.OrdinalIgnoreCase) ||
            string.Equals(reading.SensorName, "GPU Total Board Power", StringComparison.OrdinalIgnoreCase))
        {
            key = "gpu.board.power";
            return true;
        }

        key = string.Empty;
        return false;
    }

    private static bool IsCpuPackagePower(SensorReading reading)
    {
        if (!reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase))
        {
            return false;
        }

        return string.Equals(reading.SensorName, "CPU Package", StringComparison.OrdinalIgnoreCase) ||
            string.Equals(reading.SensorName, "Package", StringComparison.OrdinalIgnoreCase);
    }

    private static MetricSample? TryCreatePowerSample(string key, double value)
    {
        if (double.IsNaN(value) || double.IsInfinity(value) || value <= 0)
        {
            return null;
        }

        return new MetricSample(key, value, "W", MetricQualityFlags.Fallback);
    }
}
