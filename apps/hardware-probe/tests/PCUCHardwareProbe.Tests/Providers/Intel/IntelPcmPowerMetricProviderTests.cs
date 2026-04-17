using System.Collections.Generic;
using System.Linq;
using PCUCHardwareProbe.Models;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public sealed class IntelPcmPowerMetricProviderTests
{
    [Fact]
    public void Emits_official_intel_pcm_metrics_and_claims_conflicting_cpu_power_reading()
    {
        var provider = new IntelPcmPowerMetricProvider(
            new StubAccessor(
                new IntelPcmSnapshot(
                    PackageEnergyJoules: 91.5,
                    IntervalMicroseconds: 1_000_000,
                    CpuActiveAverageFrequencyHertz: 4_850_000_000,
                    PackageThermalHeadroomCelsius: 27)));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Power", "CPU Package", 77.0),
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Clock", "Core Effective Clocks", 4700.0),
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Temperature", "CPU Package", 72.0),
        ]).ToList();

        Assert.Contains(results, result => result.Reading?.SensorName == "CPU Package" && result.Reading.SensorType == "Power" && result.Sample is null);
        Assert.DoesNotContain(results, result => result.Reading?.SensorType == "Clock" && result.Sample is null);
        Assert.DoesNotContain(results, result => result.Reading?.SensorType == "Temperature" && result.Sample is null);

        Assert.Contains(results, result => result.Sample?.Key == "cpu.package.power" && result.Sample.Value == 91.5);
        Assert.Contains(results, result => result.Sample?.Key == "raw.clock.cpu_active_average" && result.Sample.Value == 4850.0 && result.Sample.Unit == "MHz");
        Assert.Contains(results, result => result.Sample?.Key == "raw.temperature.cpu_package_thermal_headroom" && result.Sample.Value == 27 && result.Sample.Unit == "C");
    }

    [Fact]
    public void Returns_no_metrics_when_intel_pcm_snapshot_is_unavailable()
    {
        var provider = new IntelPcmPowerMetricProvider(new StubAccessor(null));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Power", "CPU Package", 77.0),
        ]);

        Assert.Empty(results);
    }

    [Fact]
    public void Parses_pcm_sensor_server_json_into_snapshot()
    {
        const string json = """
            {
              "Interval us": 1000000,
              "Core Aggregate": {
                "Core Counters": {
                  "Core Frequency": 5100000000
                },
                "Energy Counters": {
                  "Thermal Headroom": 29
                }
              },
              "Uncore Aggregate": {
                "Uncore Counters": {
                  "Package Joules Consumed": 96.25
                }
              }
            }
            """;

        var parsed = IntelPcmJsonSnapshotParser.TryParse(json, out var snapshot);

        Assert.True(parsed);
        Assert.Equal(1_000_000, snapshot.IntervalMicroseconds);
        Assert.Equal(96.25, snapshot.PackageEnergyJoules);
        Assert.Equal(5_100_000_000, snapshot.CpuActiveAverageFrequencyHertz);
        Assert.Equal(29, snapshot.PackageThermalHeadroomCelsius);
    }

    private sealed class StubAccessor(IntelPcmSnapshot? snapshot) : IIntelPcmAccessor
    {
        public bool TryReadCurrentSnapshot(out IntelPcmSnapshot currentSnapshot)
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
