using System.Collections.Generic;
using System.Linq;
using PCUCHardwareProbe.Models;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class NvidiaNvmlPowerMetricProviderTests
{
    [Fact]
    public void Emits_gpu_package_power_and_claims_fallback_gpu_package_reading()
    {
        var provider = new NvidiaNvmlPowerMetricProvider(new StubAccessor(new NvidiaNvmlSnapshot("NVIDIA GeForce RTX 5070 Ti", 245.5)));

        var results = provider.GetMetrics(
        [
            new SensorReading("GpuNvidia", "NVIDIA GeForce RTX 5070 Ti", "Power", "GPU Package", 230.0),
        ]).ToList();

        Assert.Contains(results, result => result.Reading?.SensorName == "GPU Package" && result.Sample is null);

        var sample = Assert.Single(results.Where(result => result.Sample is not null).Select(result => result.Sample!));
        Assert.Equal("gpu.package.power", sample.Key);
        Assert.Equal(245.5, sample.Value);
        Assert.Equal("W", sample.Unit);
        Assert.Equal("valid", sample.QualityFlag);
    }

    [Fact]
    public void Returns_no_metrics_when_nvml_snapshot_is_unavailable()
    {
        var provider = new NvidiaNvmlPowerMetricProvider(new StubAccessor(null));

        var results = provider.GetMetrics(
        [
            new SensorReading("GpuNvidia", "NVIDIA GeForce RTX 5070 Ti", "Power", "GPU Package", 230.0),
        ]);

        Assert.Empty(results);
    }

    private sealed class StubAccessor(NvidiaNvmlSnapshot? snapshot) : INvidiaNvmlAccessor
    {
        public bool TryReadCurrentSnapshot(out NvidiaNvmlSnapshot currentSnapshot)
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
