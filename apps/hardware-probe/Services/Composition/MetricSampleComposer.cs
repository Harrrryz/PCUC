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

        AddMissingCoreActivity(samples, emittedMetricKeys);
        return samples;
    }

    /// <summary>
    /// 没有装 Ryzen Master SDK 时读不到核心活跃占比，用同一核心里最忙的线程的占用代替。
    /// 这时有效频率是各线程的平均值，只有一个线程忙会少一半，也换算成最忙的线程的频率。
    /// </summary>
    private static void AddMissingCoreActivity(List<MetricSample> samples, HashSet<string> emittedMetricKeys)
    {
        const string threadMarker = ".thread.";
        var cores = samples
            .Where(sample => sample.Key.StartsWith("cpu.core.", StringComparison.Ordinal) && sample.Key.Contains(threadMarker))
            .GroupBy(sample => sample.Key[..sample.Key.IndexOf(threadMarker, StringComparison.Ordinal)], sample => sample.Value)
            .ToList();
        foreach (var threadLoads in cores)
        {
            var activityKey = $"{threadLoads.Key}.c0_residency";
            if (!emittedMetricKeys.Add(activityKey))
            {
                continue;
            }

            var busiest = Math.Clamp(threadLoads.Max(), 0, 100);
            samples.Add(new MetricSample(activityKey, busiest, "Percent", MetricQualityFlags.Valid));

            var effectiveIndex = samples.FindIndex(sample => sample.Key == $"{threadLoads.Key}.effective_clock");
            var clock = samples.Find(sample => sample.Key == $"{threadLoads.Key}.clock");
            if (effectiveIndex >= 0 && clock is not null && busiest > 0)
            {
                var effective = samples[effectiveIndex];
                var corrected = Math.Min(effective.Value * busiest / threadLoads.Average(), clock.Value);
                samples[effectiveIndex] = effective with { Value = corrected };
            }
        }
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
