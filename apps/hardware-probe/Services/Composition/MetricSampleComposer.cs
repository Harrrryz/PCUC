using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class MetricSampleComposer(IEnumerable<IPowerMetricProvider>? powerMetricProviders = null) : IDisposable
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

    public void Dispose()
    {
        foreach (var provider in _powerMetricProviders.OfType<IDisposable>())
        {
            provider.Dispose();
        }
    }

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

        var cpuCoreMapper = new CpuCoreMetricMapper(readingList);
        foreach (var reading in readingList)
        {
            if (claimedReadings.Contains(reading))
            {
                continue;
            }

            if (cpuCoreMapper.TryMap(reading, out var coreKey, out var coreUnit))
            {
                // 官方 SDK 已提供的同名核心指标优先，这里只补充缺少的部分。
                if (double.IsFinite(reading.Value) && emittedMetricKeys.Add(coreKey))
                {
                    samples.Add(new MetricSample(coreKey, reading.Value, coreUnit, cpuCoreMapper.ResolveQualityFlag(reading, coreKey)));
                }

                continue;
            }

            if (HardwareReader.TryCreateSample(SensorNameQualifier.Qualify(reading), reading.SensorType, reading.Value, out var sample) && sample is not null)
            {
                samples.Add(sample with { Key = ReserveUniqueKey(sample.Key, emittedMetricKeys) });
            }
        }

        return samples;
    }

    /// <summary>
    /// 同一批次内重名的指标，第一个保持原名，之后依次加上 #2、#3。
    /// </summary>
    private static string ReserveUniqueKey(string key, HashSet<string> emittedMetricKeys)
    {
        var uniqueKey = key;
        for (var occurrence = 2; !emittedMetricKeys.Add(uniqueKey); occurrence++)
        {
            uniqueKey = $"{key}#{occurrence}";
        }

        return uniqueKey;
    }
}
