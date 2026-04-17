using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public interface IPowerMetricProvider
{
    IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings);
}

public sealed record PowerMetricResult(
    SensorReading? Reading,
    MetricSample? Sample
);
