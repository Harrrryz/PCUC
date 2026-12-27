namespace PCUCHardwareProbe.Services;

public static class MetricKeyNormalizer
{
    public static (string Key, string Unit) Normalize(string sensorName, string sensorType)
    {
        return (sensorName, sensorType) switch
        {
            ("CPU Package", "Temperature") => ("cpu.package.temp", "C"),
            ("Core Effective Clocks", "Clock") => ("cpu.effective_clock", "MHz"),
            ("CPU Package", "Power") => ("cpu.package.power", "W"),
            ("CPU VCore", "Voltage") => ("cpu.vcore", "V"),
            ("GPU Core", "Load") => ("gpu.load", "Percent"),
            ("GPU Core", "Temperature") => ("gpu.core.temp", "C"),
            ("GPU Core", "Clock") => ("gpu.core.clock", "MHz"),
            ("GPU Core", "Power") => ("gpu.core.power", "W"),
            ("Memory", "Data") => ("memory.used", "GB"),
            _ => ($"raw.{NormalizeToken(sensorType)}.{NormalizeToken(sensorName)}", ResolveDefaultUnit(sensorType))
        };
    }

    private static string ResolveDefaultUnit(string sensorType)
    {
        return sensorType switch
        {
            "Temperature" => "C",
            "Load" or "Control" or "Level" => "Percent",
            "Clock" => "MHz",
            "Voltage" => "V",
            "Current" => "A",
            "Power" => "W",
            "Fan" => "RPM",
            "Data" => "GiB",
            "SmallData" => "MiB",
            "Throughput" => "B/s",
            "Timing" => "ns",
            "Factor" => "x",
            _ => "Unknown",
        };
    }

    private static string NormalizeToken(string value)
    {
        return value
            .Trim()
            .ToLowerInvariant()
            .Replace(' ', '_')
            .Replace('/', '_')
            .Replace('-', '_');
    }
}
