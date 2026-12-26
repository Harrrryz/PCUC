using System.Text.RegularExpressions;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

/// <summary>
/// 不同内存硬件会使用相同的传感器名称，这里补上来源，避免它们归一化成同一个指标。
/// </summary>
public static partial class SensorNameQualifier
{
    public static string Qualify(SensorReading reading)
    {
        if (!string.Equals(reading.HardwareType, "Memory", StringComparison.OrdinalIgnoreCase))
        {
            return reading.SensorName;
        }

        if (string.Equals(reading.HardwareName, "Virtual Memory", StringComparison.OrdinalIgnoreCase))
        {
            return AddPrefix(reading.SensorName, "Virtual");
        }

        var slot = DimmSlotPattern().Match(reading.HardwareName);
        return slot.Success
            ? AddPrefix(reading.SensorName, $"DIMM #{slot.Groups[1].Value}")
            : reading.SensorName;
    }

    private static string AddPrefix(string sensorName, string prefix)
    {
        return sensorName.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)
            ? sensorName
            : $"{prefix} {sensorName}";
    }

    [GeneratedRegex(@"\(#(\d+)\)\s*$")]
    private static partial Regex DimmSlotPattern();
}
