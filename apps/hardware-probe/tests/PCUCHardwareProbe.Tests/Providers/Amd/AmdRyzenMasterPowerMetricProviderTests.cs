using System.Collections.Generic;
using System.Linq;
using PCUCHardwareProbe.Models;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class AmdRyzenMasterPowerMetricProviderTests
{
    [Fact]
    public void Emits_cpu_ppt_power_and_claims_conflicting_cpu_power_readings()
    {
        var provider = new AmdRyzenMasterPowerMetricProvider(new StubAccessor(new AmdRyzenMasterSnapshot(88.5)));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "Package", 0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 0),
        ]).ToList();

        Assert.Contains(results, result => result.Reading?.SensorName == "Package" && result.Sample is null);
        Assert.Contains(results, result => result.Reading?.SensorName == "CPU Package" && result.Sample is null);

        var sample = Assert.Single(results.Where(result => result.Sample is not null).Select(result => result.Sample!));
        Assert.Equal("cpu.ppt.power", sample.Key);
        Assert.Equal(88.5, sample.Value);
        Assert.Equal("W", sample.Unit);
        Assert.Equal("valid", sample.QualityFlag);
    }

    [Fact]
    public void Emits_only_the_limits_that_could_be_read()
    {
        var provider = new AmdRyzenMasterPowerMetricProvider(new StubAccessor(new AmdRyzenMasterSnapshot(
            Limits: new AmdRyzenMasterLimits(PptLimitWatts: 162, TdcAmps: 90, TdcLimitAmps: 120, EdcLimitAmps: double.NaN))));

        var samples = provider
            .GetMetrics([new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "Package", 0)])
            .Where(result => result.Sample is not null)
            .Select(result => (result.Sample!.Key, result.Sample.Value, result.Sample.Unit));

        Assert.Equal([("cpu.ppt.limit", 162, "W"), ("cpu.tdc.current", 90, "A"), ("cpu.tdc.limit", 120, "A")], samples);
    }

    [Fact]
    public void Returns_no_metrics_when_sdk_snapshot_is_unavailable()
    {
        var provider = new AmdRyzenMasterPowerMetricProvider(new StubAccessor(null));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "Package", 0),
        ]);

        Assert.Empty(results);
    }

    [Fact]
    public void Emits_official_cpu_metrics_and_claims_conflicting_readings_when_available()
    {
        var provider = new AmdRyzenMasterPowerMetricProvider(
            new StubAccessor(
                new AmdRyzenMasterSnapshot(
                    PptWatts: 88.5,
                    CpuPackageTemperatureCelsius: 71.25,
                    CpuEffectiveClockMhz: 5123.5,
                    CpuVcoreVolts: 1.245)));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 42.0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Temperature", "CPU Package", 67.5),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Clock", "Core Effective Clocks", 4900.0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Voltage", "CPU VCore", 1.1),
        ]).ToList();

        Assert.Contains(results, result => result.Reading?.SensorName == "CPU Package" && result.Reading.SensorType == "Power" && result.Sample is null);
        Assert.Contains(results, result => result.Reading?.SensorName == "CPU Package" && result.Reading.SensorType == "Temperature" && result.Sample is null);
        Assert.Contains(results, result => result.Reading?.SensorName == "Core Effective Clocks" && result.Sample is null);
        Assert.Contains(results, result => result.Reading?.SensorName == "CPU VCore" && result.Sample is null);

        Assert.Contains(results, result => result.Sample?.Key == "cpu.ppt.power" && result.Sample.Value == 88.5);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.package.temp" && result.Sample.Value == 71.25);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.effective_clock" && result.Sample.Value == 5123.5);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.vcore" && result.Sample.Value == 1.245);
    }

    [Fact]
    public void Emits_non_power_official_cpu_metrics_even_when_ppt_is_unavailable()
    {
        var provider = new AmdRyzenMasterPowerMetricProvider(
            new StubAccessor(
                new AmdRyzenMasterSnapshot(
                    CpuPackageTemperatureCelsius: 68.5,
                    CpuEffectiveClockMhz: 4987.25,
                    CpuVcoreVolts: 1.18)));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Temperature", "CPU Package", 67.5),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Clock", "Core Effective Clocks", 4900.0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Voltage", "CPU VCore", 1.1),
        ]).ToList();

        Assert.DoesNotContain(results, result => result.Sample?.Key == "cpu.ppt.power");
        Assert.Contains(results, result => result.Sample?.Key == "cpu.package.temp" && result.Sample.Value == 68.5);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.effective_clock" && result.Sample.Value == 4987.25);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.vcore" && result.Sample.Value == 1.18);
    }

    [Fact]
    public void Emits_per_core_official_cpu_metrics_when_available()
    {
        var provider = new AmdRyzenMasterPowerMetricProvider(
            new StubAccessor(
                new AmdRyzenMasterSnapshot(
                    CpuCoreSnapshots:
                    [
                        new AmdRyzenMasterCoreSnapshot(
                            CoreIndex: 0,
                            CurrentFrequencyMhz: 5375.0,
                            EffectiveFrequencyMhz: 3209.7,
                            C0ResidencyPercent: 59.8,
                            TemperatureCelsius: 51.7),
                        new AmdRyzenMasterCoreSnapshot(
                            CoreIndex: 1,
                            CurrentFrequencyMhz: 4949.7,
                            EffectiveFrequencyMhz: 1952.4,
                            C0ResidencyPercent: 38.2,
                            TemperatureCelsius: 50.5),
                    ])));

        var results = provider.GetMetrics(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 42.0),
        ]).ToList();

        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.0.clock" && result.Sample.Value == 5375.0 && result.Sample.Unit == "MHz");
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.0.effective_clock" && result.Sample.Value == 3209.7 && result.Sample.Unit == "MHz");
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.0.c0_residency" && result.Sample.Value == 59.8 && result.Sample.Unit == "Percent");
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.0.temp" && result.Sample.Value == 51.7 && result.Sample.Unit == "C");
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.1.clock" && result.Sample.Value == 4949.7);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.1.effective_clock" && result.Sample.Value == 1952.4);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.1.c0_residency" && result.Sample.Value == 38.2);
        Assert.Contains(results, result => result.Sample?.Key == "cpu.core.1.temp" && result.Sample.Value == 50.5);
    }

    private sealed class StubAccessor(AmdRyzenMasterSnapshot? snapshot) : IAmdRyzenMasterAccessor
    {
        public bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot)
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
