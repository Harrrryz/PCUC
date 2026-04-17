using System.Collections.Generic;
using System.Linq;
using PCUCHardwareProbe.Models;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class AmdAdlxPowerMetricProviderTests
{
    [Fact]
    public void Emits_gpu_power_metrics_from_adlx_snapshot_and_claims_fallback_readings()
    {
        var provider = new AmdAdlxPowerMetricProvider(new StubAccessor(new AmdAdlxSnapshot(55.2, 61.4)));

        var results = provider.GetMetrics(
        [
            new SensorReading("GpuAmd", "AMD Radeon", "Power", "GPU Package", 48.0),
            new SensorReading("GpuAmd", "AMD Radeon", "Power", "GPU Total Board Power", 53.0),
        ]).ToList();

        Assert.Contains(results, result => result.Reading?.SensorName == "GPU Package" && result.Sample is null);
        Assert.Contains(results, result => result.Reading?.SensorName == "GPU Total Board Power" && result.Sample is null);

        var samples = results.Where(result => result.Sample is not null)
            .Select(result => result.Sample!)
            .OrderBy(sample => sample.Key)
            .ToList();

        Assert.Collection(
            samples,
            sample =>
            {
                Assert.Equal("gpu.board.power", sample.Key);
                Assert.Equal(61.4, sample.Value);
                Assert.Equal("W", sample.Unit);
                Assert.Equal("valid", sample.QualityFlag);
            },
            sample =>
            {
                Assert.Equal("gpu.package.power", sample.Key);
                Assert.Equal(55.2, sample.Value);
                Assert.Equal("W", sample.Unit);
                Assert.Equal("valid", sample.QualityFlag);
            });
    }

    [Fact]
    public void Returns_no_metrics_when_adlx_snapshot_is_unavailable()
    {
        var provider = new AmdAdlxPowerMetricProvider(new StubAccessor(null));

        var results = provider.GetMetrics(
        [
            new SensorReading("GpuAmd", "AMD Radeon", "Power", "GPU Package", 48.0),
        ]);

        Assert.Empty(results);
    }

    private sealed class StubAccessor(AmdAdlxSnapshot? snapshot) : IAmdAdlxAccessor
    {
        public bool TryReadCurrentSnapshot(out AmdAdlxSnapshot currentSnapshot)
        {
            if (snapshot is null)
            {
                currentSnapshot = default;
                return false;
            }

            currentSnapshot = snapshot.Value;
            return true;
        }
    }
}
