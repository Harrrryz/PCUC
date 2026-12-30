using System.Globalization;
using System.Text.RegularExpressions;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

/// <summary>
/// Intel 的核心分别叫 <c>CPU Core #1</c>、<c>P-Core #1</c>、<c>E-Core #1</c>，后两种各自从 1 编号。
/// 频率传感器的序号才是整颗 CPU 里的编号，用它把名称对应到核心。
/// </summary>
public sealed partial class IntelCoreMetricMapper : ICpuCoreMetricMapper
{
    private readonly Dictionary<string, int> _coreByName = [];
    private readonly HashSet<string> _readableTypes = [];

    public IntelCoreMetricMapper(IReadOnlyList<SensorReading> readings)
    {
        foreach (var reading in readings.Where(IsIntelCpu))
        {
            if (reading.SensorType == "Clock" && reading.Index > 0 && CoreNamePattern().IsMatch(reading.SensorName))
            {
                _coreByName[reading.SensorName] = reading.Index - 1;
            }

            if (reading.Value != 0)
            {
                _readableTypes.Add(reading.SensorType);
            }
        }
    }

    public static bool IsIntelCpu(SensorReading reading) =>
        reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase) &&
        reading.HardwareName.Contains("Intel", StringComparison.OrdinalIgnoreCase);

    // 所有核心同时为 0 说明没有读取权限；线程负载不需要权限，可以真的为 0。
    public string ResolveQualityFlag(SensorReading reading, string key) =>
        reading.SensorType == "Load" || _readableTypes.Contains(reading.SensorType)
            ? MetricQualityFlags.Valid
            : MetricQualityFlags.Unsupported;

    public bool TryMap(SensorReading reading, out string key, out string unit)
    {
        (key, unit) = (string.Empty, string.Empty);
        if (!IsIntelCpu(reading))
        {
            return false;
        }

        if (reading.SensorType == "Load")
        {
            var match = ThreadPattern().Match(reading.SensorName);
            if (!match.Success)
            {
                return false;
            }

            var thread = match.Groups[2].Success ? ParseIndex(match.Groups[2]) : 0;
            (key, unit) = (CpuCoreMetricMapper.BuildKey(ParseIndex(match.Groups[1]), $"thread.{thread}.load"), "Percent");
            return true;
        }

        var (metric, metricUnit) = reading.SensorType switch
        {
            "Clock" => ("clock", "MHz"),
            "Temperature" => ("temp", "C"),
            "Voltage" => ("vid", "V"),
            _ => (string.Empty, string.Empty),
        };
        if (metric.Length == 0 || !_coreByName.TryGetValue(reading.SensorName, out var coreIndex))
        {
            return false;
        }

        (key, unit) = (CpuCoreMetricMapper.BuildKey(coreIndex, metric), metricUnit);
        return true;
    }

    private static int ParseIndex(Group group) => int.Parse(group.ValueSpan, CultureInfo.InvariantCulture) - 1;

    [GeneratedRegex(@"^(?:CPU |P-|E-)Core #\d+$")]
    private static partial Regex CoreNamePattern();

    [GeneratedRegex(@"^CPU Core #(\d+)(?: Thread #(\d+))?$")]
    private static partial Regex ThreadPattern();
}