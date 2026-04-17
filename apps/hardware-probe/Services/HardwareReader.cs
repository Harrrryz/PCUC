using LibreHardwareMonitor.Hardware;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class HardwareReader : IDisposable
{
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
        var samples = new List<MetricSample>();

        foreach (var hardware in _computer.Hardware)
        {
            CollectHardwareSamples(hardware, samples);
        }

        return new ProbeEnvelope(
            DateTimeOffset.UtcNow.ToString("O"),
            "hardware-probe",
            samples
        );
    }

    public void Dispose()
    {
        _computer.Close();
    }

    private static void CollectHardwareSamples(IHardware hardware, ICollection<MetricSample> samples)
    {
        hardware.Update();

        foreach (var sensor in hardware.Sensors)
        {
            if (sensor.Value is null)
            {
                continue;
            }

            if (TryCreateSample(sensor.Name, sensor.SensorType.ToString(), sensor.Value.Value, out var sample) && sample is not null)
            {
                samples.Add(sample);
            }
        }

        foreach (var child in hardware.SubHardware)
        {
            CollectHardwareSamples(child, samples);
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
        sample = new MetricSample(key, rawValue, unit);
        return true;
    }
}
