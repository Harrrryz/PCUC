using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class MetricSampleComposer(IEnumerable<IPowerMetricProvider>? powerMetricProviders = null)
{
    private readonly IReadOnlyList<IPowerMetricProvider> _powerMetricProviders =
        powerMetricProviders?.ToList() ??
        [
            new AmdRyzenMasterPowerMetricProvider(),
            new IntelPcmPowerMetricProvider(),
            new AmdAdlxPowerMetricProvider(),
            new NvidiaNvmlPowerMetricProvider(),
            new LibreHardwareMonitorPowerMetricProvider(),
        ];

    public IReadOnlyList<MetricSample> Compose(IEnumerable<SensorReading> readings)
    {
        var readingList = readings.ToList();
        var samples = new List<MetricSample>();
        var claimedReadings = new HashSet<SensorReading>();
        var emittedMetricKeys = new HashSet<string>(StringComparer.Ordinal);

        foreach (var provider in _powerMetricProviders)
        {
            var availableReadings = readingList
                .Where(reading => !claimedReadings.Contains(reading))
                .ToList();

            foreach (var result in provider.GetMetrics(availableReadings))
            {
                if (result.Reading is not null)
                {
                    claimedReadings.Add(result.Reading);
                }

                if (result.Sample is null)
                {
                    continue;
                }

                if (emittedMetricKeys.Add(result.Sample.Key))
                {
                    samples.Add(result.Sample);
                }
            }
        }

        foreach (var reading in readingList)
        {
            if (claimedReadings.Contains(reading))
            {
                continue;
            }

            if (HardwareReader.TryCreateSample(reading.SensorName, reading.SensorType, reading.Value, out var sample) && sample is not null)
            {
                samples.Add(sample);
            }
        }

        return samples;
    }
}
