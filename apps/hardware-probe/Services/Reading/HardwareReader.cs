using LibreHardwareMonitor.Hardware;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class HardwareReader : IDisposable
{
    private readonly MetricSampleComposer _composer = new();
    private readonly Computer _computer = new()
    {
        IsCpuEnabled = true,
        IsGpuEnabled = true,
        IsMemoryEnabled = true,
        IsMotherboardEnabled = true,
    };

    public HardwareReader()
    {
        _computer.Open();
    }

    public ProbeEnvelope ReadOnce()
    {
        var readings = new List<SensorReading>();

        foreach (var hardware in _computer.Hardware)
        {
            CollectHardwareReadings(hardware, readings);
        }

        return new ProbeEnvelope(
            DateTimeOffset.UtcNow.ToString("O"),
            "hardware-probe",
            _composer.Compose(readings)
        );
    }

    public void Dispose()
    {
        _composer.Dispose();
        _computer.Close();
    }

    private static void CollectHardwareReadings(IHardware hardware, ICollection<SensorReading> readings)
    {
        hardware.Update();

        foreach (var sensor in hardware.Sensors)
        {
            if (sensor.Value is null)
            {
                continue;
            }

            readings.Add(new SensorReading(
                hardware.HardwareType.ToString(),
                hardware.Name,
                sensor.SensorType.ToString(),
                sensor.Name,
                sensor.Value.Value));
        }

        foreach (var child in hardware.SubHardware)
        {
            CollectHardwareReadings(child, readings);
        }
    }

    public static bool TryCreateSample(string sensorName, string sensorType, double rawValue, out MetricSample? sample)
    {
        if (double.IsNaN(rawValue) || double.IsInfinity(rawValue))
        {
            sample = null;
            return false;
        }

        var (key, unit) = MetricKeyNormalizer.Normalize(sensorName, sensorType);
        sample = new MetricSample(key, rawValue, unit, ResolveQualityFlag(sensorType, rawValue));
        return true;
    }

    private static string ResolveQualityFlag(string sensorType, double rawValue)
    {
        if (!string.Equals(sensorType, "Temperature", StringComparison.OrdinalIgnoreCase))
        {
            return MetricQualityFlags.Valid;
        }

        if (rawValue == 0)
        {
            return MetricQualityFlags.InvalidZero;
        }

        if (rawValue == 255)
        {
            return MetricQualityFlags.SentinelValue;
        }

        return MetricQualityFlags.Valid;
    }
}
