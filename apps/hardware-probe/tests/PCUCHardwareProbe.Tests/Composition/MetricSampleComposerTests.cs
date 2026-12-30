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
        var composer = new MetricSampleComposer([new LibreHardwareMonitorPowerMetricProvider()]);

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
        var composer = new MetricSampleComposer([new LibreHardwareMonitorPowerMetricProvider()]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "Package", 0),
        ]);

        Assert.Empty(samples);
    }

    [Fact]
    public void Derives_core_activity_when_the_sdk_does_not_provide_it()
    {
        const string cpu = "AMD Ryzen 9 9900X";
        SensorReading[] readings =
        [
            new("Cpu", cpu, "Clock", "Core #1", 5000),
            new("Cpu", cpu, "Clock", "Core #1 (Effective)", 2450),
            new("Cpu", cpu, "Load", "CPU Core #1", 100),
            new("Cpu", cpu, "Load", "CPU Core #2", 0),
        ];

        // 两个线程平均是 2450，只有一个线程忙，所以这个核心其实跑在 4900。
        var derived = new MetricSampleComposer([]).Compose(readings);
        Assert.Equal(100, Assert.Single(derived, sample => sample.Key.EndsWith("c0_residency")).Value);
        Assert.Equal(4900, Assert.Single(derived, sample => sample.Key == "cpu.core.0.effective_clock").Value);

        var official = new StubPowerMetricProvider(new MetricSample("cpu.core.0.c0_residency", 79, "Percent"));
        var samples = new MetricSampleComposer([official]).Compose(readings);
        Assert.Equal(79, Assert.Single(samples, sample => sample.Key.EndsWith("c0_residency")).Value);
    }

    [Fact]
    public void Promotes_gpu_package_power_to_stable_metric_key()
    {
        var composer = new MetricSampleComposer([new LibreHardwareMonitorPowerMetricProvider()]);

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

        Assert.Contains(samples, sample => sample.Key == "cpu.core.0.clock" && sample.Value == 5375.0);
        Assert.Contains(samples, sample => sample.Key == "cpu.core.0.effective_clock" && sample.Value == 3209.7);
        Assert.Contains(samples, sample => sample.Key == "cpu.core.0.c0_residency" && sample.Value == 59.8);
        Assert.Contains(samples, sample => sample.Key == "cpu.core.0.temp" && sample.Value == 51.7);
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

    [Fact]
    public void Keeps_physical_virtual_and_dimm_memory_metrics_separate()
    {
        var composer = new MetricSampleComposer([]);

        var samples = composer.Compose(
        [
            new SensorReading("Memory", "Virtual Memory", "Data", "Memory Used", 51),
            new SensorReading("Memory", "Virtual Memory", "Load", "Memory", 78),
            new SensorReading("Memory", "Total Memory", "Data", "Memory Used", 24),
            new SensorReading("Memory", "Total Memory", "Load", "Memory", 52),
            new SensorReading("Memory", "G Skill (#1)", "Data", "Capacity", 24),
            new SensorReading("Memory", "G Skill (#3)", "Data", "Capacity", 32),
            new SensorReading("Memory", "G Skill (#3)", "Temperature", "DIMM #3", 39),
        ]);

        Assert.Equal(
            [
                ("raw.data.virtual_memory_used", 51.0),
                ("raw.load.virtual_memory", 78.0),
                ("raw.data.memory_used", 24.0),
                ("raw.load.memory", 52.0),
                ("raw.data.dimm_#1_capacity", 24.0),
                ("raw.data.dimm_#3_capacity", 32.0),
                ("raw.temperature.dimm_#3", 39.0),
            ],
            samples.Select(sample => (sample.Key, sample.Value)));
    }

    [Fact]
    public void Unifies_core_metrics_and_prefers_official_values_including_sleeping_cores()
    {
        const string cpu = "AMD Ryzen 9 9900X";
        var composer = new MetricSampleComposer(
        [
            new AmdRyzenMasterPowerMetricProvider(
                new StubRyzenMasterAccessor(
                    new AmdRyzenMasterSnapshot(
                        CpuCoreSnapshots: [new AmdRyzenMasterCoreSnapshot(0, 5375.0, 0, 0, 40.0)]))),
        ]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", cpu, "Clock", "Core #1", 4225),
            new SensorReading("Cpu", cpu, "Clock", "Core #1 (Effective)", 12),
            new SensorReading("Cpu", cpu, "Clock", "Core #2", 3000),
            new SensorReading("Cpu", cpu, "Clock", "Core #2 (Effective)", 900),
            new SensorReading("Cpu", cpu, "Power", "Core #2 (SMU)", 4.5),
            new SensorReading("Cpu", cpu, "Voltage", "Core #2 VID", 1.2),
            new SensorReading("Cpu", cpu, "Load", "CPU Core #1", 10),
            new SensorReading("Cpu", cpu, "Load", "CPU Core #2", 20),
            new SensorReading("Cpu", cpu, "Load", "CPU Core #3", 30),
            new SensorReading("Cpu", cpu, "Load", "CPU Core #4", 30),
        ]);

        var values = samples.ToDictionary(sample => sample.Key, sample => sample.Value);
        Assert.Equal(5375.0, values["cpu.core.0.clock"]);
        Assert.Equal(0, values["cpu.core.0.effective_clock"]);
        Assert.Equal(0, values["cpu.core.0.c0_residency"]);
        Assert.Equal(3000, values["cpu.core.1.clock"]);
        Assert.Equal(900, values["cpu.core.1.effective_clock"]);
        Assert.Equal(4.5, values["cpu.core.1.power"]);
        Assert.Equal(1.2, values["cpu.core.1.vid"]);
        Assert.Equal(20, values["cpu.core.0.thread.1.load"]);
        Assert.Equal(30, values["cpu.core.1.thread.0.load"]);
        Assert.DoesNotContain(samples, sample => sample.Key.StartsWith("raw."));
    }

    [Theory]
    [InlineData(0, "unsupported")]
    [InlineData(900, "valid")]
    public void Distinguishes_unreadable_core_sensors_from_sleeping_cores(double otherCore, string expected)
    {
        const string cpu = "AMD Ryzen 9 9900X";
        var composer = new MetricSampleComposer([]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", cpu, "Clock", "Core #1 (Effective)", 0),
            new SensorReading("Cpu", cpu, "Clock", "Core #2 (Effective)", otherCore),
            new SensorReading("Cpu", cpu, "Clock", "Core #1", 0),
            new SensorReading("Cpu", cpu, "Load", "CPU Core #1", 0),
        ]);

        Assert.Equal(expected, samples.Single(sample => sample.Key == "cpu.core.0.effective_clock").QualityFlag);
        Assert.Equal("valid", samples.Single(sample => sample.Key == "cpu.core.0.thread.0.load").QualityFlag);
    }

    [Theory]
    [InlineData(5400, 0.38, "unsupported")]
    [InlineData(5400, 1.2, "valid")]
    [InlineData(600, 0.38, "valid")]
    public void Flags_core_vid_that_cannot_sustain_the_running_clock(double clock, double vid, string expected)
    {
        var composer = new MetricSampleComposer([]);

        var samples = composer.Compose(
        [
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Clock", "Core #1", clock),
            new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Voltage", "Core #1 VID", vid),
        ]);

        Assert.Equal(expected, samples.Single(sample => sample.Key == "cpu.core.0.vid").QualityFlag);
        Assert.Equal("valid", samples.Single(sample => sample.Key == "cpu.core.0.clock").QualityFlag);
    }

    [Fact]
    public void Numbers_remaining_duplicate_metric_keys()
    {
        var composer = new MetricSampleComposer([]);

        var samples = composer.Compose(
        [
            new SensorReading("GpuNvidia", "NVIDIA", "Load", "D3D Copy", 1),
            new SensorReading("GpuNvidia", "NVIDIA", "Load", "D3D Copy", 2),
            new SensorReading("GpuNvidia", "NVIDIA", "Load", "D3D Copy", 3),
        ]);

        Assert.Equal(
            ["raw.load.d3d_copy", "raw.load.d3d_copy#2", "raw.load.d3d_copy#3"],
            samples.Select(sample => sample.Key));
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
