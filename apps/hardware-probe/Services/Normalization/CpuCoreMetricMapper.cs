using System.Globalization;
using System.Text.RegularExpressions;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

/// <summary>
/// 把 LibreHardwareMonitor 的 AMD 逐核心传感器映射为从 0 开始编号的 <c>cpu.core.N.*</c> 指标，
/// 编号与 Ryzen Master SDK 以及系统的物理核心顺序一致。
/// </summary>
public sealed partial class CpuCoreMetricMapper : ICpuCoreMetricMapper
{
    private const double RunningClockMhz = 3000;
    private const double MinimumRunningVoltage = 0.6;

    private readonly int _threadsPerCore;
    private readonly bool _hasReliableVid;
    private readonly HashSet<string> _readableMetrics = [];

    public CpuCoreMetricMapper(IReadOnlyList<SensorReading> readings)
    {
        var coreCount = readings.Count(reading => IsAmdCpu(reading) &&
            reading.SensorType == "Clock" && CorePattern().IsMatch(reading.SensorName));
        var threadCount = readings.Count(reading => IsAmdCpu(reading) &&
            reading.SensorType == "Load" && ThreadPattern().IsMatch(reading.SensorName));
        _threadsPerCore = coreCount > 0 && threadCount % coreCount == 0 ? threadCount / coreCount : 0;
        _hasReliableVid = !HasImplausibleVid(readings);
        foreach (var reading in readings)
        {
            if (reading.Value != 0 && TryMap(reading, out var key, out _))
            {
                _readableMetrics.Add(MetricName(key));
            }
        }
    }

    /// <summary>
    /// 部分新架构（如 Zen 5）读到的逐核心 VID 不是真实电压，这类数值不能用于调校。
    /// </summary>
    public string ResolveQualityFlag(SensorReading reading, string key)
    {
        // 所有核心同时为 0 说明没有读取权限，而不是都在休眠；线程负载不需要权限，可以真的为 0。
        var isUnreadable = reading.SensorType != "Load" && !_readableMetrics.Contains(MetricName(key));
        return isUnreadable || reading.SensorType == "Voltage" && !_hasReliableVid
            ? MetricQualityFlags.Unsupported
            : MetricQualityFlags.Valid;
    }

    private static string MetricName(string key) => key[(key.LastIndexOf('.') + 1)..];

    private static bool HasImplausibleVid(IReadOnlyList<SensorReading> readings)
    {
        var runningCores = new HashSet<int>();
        foreach (var reading in readings.Where(reading => IsAmdCpu(reading) && reading.SensorType == "Clock"))
        {
            if (reading.Value >= RunningClockMhz && TryReadIndex(CorePattern(), reading.SensorName, out var coreIndex))
            {
                runningCores.Add(coreIndex);
            }
        }

        return readings.Any(reading => IsAmdCpu(reading) &&
            reading.SensorType == "Voltage" &&
            reading.Value < MinimumRunningVoltage &&
            TryReadIndex(VidPattern(), reading.SensorName, out var coreIndex) &&
            runningCores.Contains(coreIndex));
    }

    public static string BuildKey(int coreIndex, string metric) => $"cpu.core.{coreIndex}.{metric}";

    public bool TryMap(SensorReading reading, out string key, out string unit)
    {
        (key, unit) = (string.Empty, string.Empty);
        if (!IsAmdCpu(reading))
        {
            return false;
        }

        if (reading.SensorType == "Load")
        {
            if (_threadsPerCore == 0 || !TryReadIndex(ThreadPattern(), reading.SensorName, out var threadIndex))
            {
                return false;
            }

            key = BuildKey(threadIndex / _threadsPerCore, $"thread.{threadIndex % _threadsPerCore}.load");
            unit = "Percent";
            return true;
        }

        var (pattern, metric, metricUnit) = reading.SensorType switch
        {
            "Clock" when reading.SensorName.EndsWith("(Effective)", StringComparison.Ordinal) =>
                (EffectiveClockPattern(), "effective_clock", "MHz"),
            "Clock" => (CorePattern(), "clock", "MHz"),
            "Power" => (PowerPattern(), "power", "W"),
            "Voltage" => (VidPattern(), "vid", "V"),
            "Factor" => (CorePattern(), "multiplier", "x"),
            _ => (null, string.Empty, string.Empty),
        };
        if (pattern is null || !TryReadIndex(pattern, reading.SensorName, out var coreIndex))
        {
            return false;
        }

        key = BuildKey(coreIndex, metric);
        unit = metricUnit;
        return true;
    }

    private static bool IsAmdCpu(SensorReading reading)
    {
        return reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase) &&
            reading.HardwareName.Contains("AMD", StringComparison.OrdinalIgnoreCase);
    }

    private static bool TryReadIndex(Regex pattern, string sensorName, out int index)
    {
        var match = pattern.Match(sensorName);
        index = match.Success ? int.Parse(match.Groups[1].ValueSpan, CultureInfo.InvariantCulture) - 1 : -1;
        return index >= 0;
    }

    [GeneratedRegex(@"^Core #(\d+)$")]
    private static partial Regex CorePattern();

    [GeneratedRegex(@"^Core #(\d+) \(Effective\)$")]
    private static partial Regex EffectiveClockPattern();

    [GeneratedRegex(@"^Core #(\d+) \(SMU\)$")]
    private static partial Regex PowerPattern();

    [GeneratedRegex(@"^Core #(\d+) VID$")]
    private static partial Regex VidPattern();

    [GeneratedRegex(@"^CPU Core #(\d+)$")]
    private static partial Regex ThreadPattern();
}
