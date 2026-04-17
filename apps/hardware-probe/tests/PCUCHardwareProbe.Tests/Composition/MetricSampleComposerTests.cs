using System.Collections.Generic;
using System.Linq;
using PCUCHardwareProbe.Models;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class MetricSampleComposerTests
{
    [Fact]
    public void Filters_invalid_cpu_package_power_without_falling_back_to_raw_sample()
    {
        var composer = new MetricSampleComposer();

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Temperature", "CPU Package", 67.5),
        ]);

        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.package.power");
        Assert.DoesNotContain(samples, sample => sample.Key == "raw.power.cpu_package");
        Assert.Contains(samples, sample => sample.Key == "cpu.package.temp" && sample.Value == 67.5);
    }

    [Fact]
    public void Filters_invalid_package_power_from_real_world_cpu_sensor_name()
    {
        var composer = new MetricSampleComposer();

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "Package", 0),
        ]);

        Assert.Empty(samples);
    }

    [Fact]
    public void Promotes_gpu_package_power_to_stable_metric_key()
    {
        var composer = new MetricSampleComposer();

        var samples = composer.Compose(
        [
            new SensorReading("GpuAmd", "AMD Radeon", "Power", "GPU Package", 45.213),
        ]);

        var powerSample = Assert.Single(samples);
        Assert.Equal("gpu.package.power", powerSample.Key);
        Assert.Equal("W", powerSample.Unit);
        Assert.Equal(45.213, powerSample.Value);
        Assert.Equal("fallback", powerSample.QualityFlag);
    }

    [Fact]
    public void Uses_provider_priority_when_multiple_providers_offer_same_metric_key()
    {
        var preferredProvider = new StubPowerMetricProvider(new MetricSample("cpu.package.power", 88.0, "W"));
        var fallbackProvider = new StubPowerMetricProvider(new MetricSample("cpu.package.power", 42.0, "W"));
        var composer = new MetricSampleComposer([preferredProvider, fallbackProvider]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 12.0),
        ]);

        var powerSample = Assert.Single(samples);
        Assert.Equal(88.0, powerSample.Value);
    }

    [Fact]
    public void Suppresses_cpu_package_fallback_when_official_cpu_ppt_metric_is_available()
    {
        var composer = new MetricSampleComposer(
        [
            new AmdRyzenMasterPowerMetricProvider(new StubRyzenMasterAccessor(new AmdRyzenMasterSnapshot(88.0))),
            new LibreHardwareMonitorPowerMetricProvider(),
        ]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 42.0),
        ]);

        Assert.Contains(samples, sample => sample.Key == "cpu.ppt.power" && sample.Value == 88.0);
        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.package.power");
    }

    [Fact]
    public void Prefers_official_amd_sdk_cpu_metrics_over_generic_sensor_samples()
    {
        var composer = new MetricSampleComposer(
        [
            new AmdRyzenMasterPowerMetricProvider(
                new StubRyzenMasterAccessor(
                    new AmdRyzenMasterSnapshot(
                        PptWatts: 88.0,
                        CpuPackageTemperatureCelsius: 71.5,
                        CpuEffectiveClockMhz: 5050.0,
                        CpuVcoreVolts: 1.22))),
        ]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 42.0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Temperature", "CPU Package", 67.5),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Clock", "Core Effective Clocks", 4900.0),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Voltage", "CPU VCore", 1.1),
        ]);

        Assert.Contains(samples, sample => sample.Key == "cpu.ppt.power" && sample.Value == 88.0);
        Assert.Contains(samples, sample => sample.Key == "cpu.package.temp" && sample.Value == 71.5);
        Assert.Contains(samples, sample => sample.Key == "cpu.effective_clock" && sample.Value == 5050.0);
        Assert.Contains(samples, sample => sample.Key == "cpu.vcore" && sample.Value == 1.22);

        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.package.power");
        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.package.temp" && sample.Value == 67.5);
        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.effective_clock" && sample.Value == 4900.0);
        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.vcore" && sample.Value == 1.1);
    }

    [Fact]
    public void Includes_per_core_official_amd_sdk_metrics_in_composed_samples()
    {
        var composer = new MetricSampleComposer(
        [
            new AmdRyzenMasterPowerMetricProvider(
                new StubRyzenMasterAccessor(
                    new AmdRyzenMasterSnapshot(
                        CpuCoreSnapshots:
                        [
                            new AmdRyzenMasterCoreSnapshot(
                                CoreIndex: 0,
                                CurrentFrequencyMhz: 5375.0,
                                EffectiveFrequencyMhz: 3209.7,
                                C0ResidencyPercent: 59.8,
                                TemperatureCelsius: 51.7),
                        ]))),
        ]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "CPU Package", 42.0),
        ]);

        Assert.Contains(samples, sample => sample.Key == "raw.clock.cpu_core_0_current" && sample.Value == 5375.0);
        Assert.Contains(samples, sample => sample.Key == "raw.clock.cpu_core_0_effective" && sample.Value == 3209.7);
        Assert.Contains(samples, sample => sample.Key == "raw.load.cpu_core_0_c0_residency" && sample.Value == 59.8);
        Assert.Contains(samples, sample => sample.Key == "raw.temperature.cpu_core_0" && sample.Value == 51.7);
    }

    [Fact]
    public void Prefers_official_intel_pcm_cpu_power_while_preserving_generic_temp_clock_and_voltage_samples()
    {
        var composer = new MetricSampleComposer(
        [
            new IntelPcmPowerMetricProvider(
                new StubIntelPcmAccessor(
                    new IntelPcmSnapshot(
                        PackageEnergyJoules: 82.5,
                        IntervalMicroseconds: 1_000_000,
                        CpuActiveAverageFrequencyHertz: 4_920_000_000,
                        PackageThermalHeadroomCelsius: 24))),
            new LibreHardwareMonitorPowerMetricProvider(),
        ]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Power", "CPU Package", 66.0),
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Temperature", "CPU Package", 74.0),
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Clock", "Core Effective Clocks", 4680.0),
            new SensorReading("Cpu", "Intel Core Ultra 9 285K", "Voltage", "CPU VCore", 1.19),
        ]);

        Assert.Contains(samples, sample => sample.Key == "cpu.package.power" && sample.Value == 82.5);
        Assert.DoesNotContain(samples, sample => sample.Key == "cpu.package.power" && sample.Value == 66.0);

        Assert.Contains(samples, sample => sample.Key == "raw.clock.cpu_active_average" && sample.Value == 4920.0);
        Assert.Contains(samples, sample => sample.Key == "raw.temperature.cpu_package_thermal_headroom" && sample.Value == 24);

        Assert.Contains(samples, sample => sample.Key == "cpu.package.temp" && sample.Value == 74.0);
        Assert.Contains(samples, sample => sample.Key == "cpu.effective_clock" && sample.Value == 4680.0);
        Assert.Contains(samples, sample => sample.Key == "cpu.vcore" && sample.Value == 1.19);
    }

    private sealed class StubPowerMetricProvider(MetricSample sample) : IPowerMetricProvider
    {
        public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
        {
            return readings.Select(reading => new PowerMetricResult(reading, sample));
        }
    }

    private sealed class StubRyzenMasterAccessor(AmdRyzenMasterSnapshot snapshot) : IAmdRyzenMasterAccessor
    {
        public bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot)
        {
            currentSnapshot = snapshot;
            return true;
        }
    }

    private sealed class StubIntelPcmAccessor(IntelPcmSnapshot snapshot) : IIntelPcmAccessor
    {
        public bool TryReadCurrentSnapshot(out IntelPcmSnapshot currentSnapshot)
        {
            currentSnapshot = snapshot;
            return true;
        }
    }
}
