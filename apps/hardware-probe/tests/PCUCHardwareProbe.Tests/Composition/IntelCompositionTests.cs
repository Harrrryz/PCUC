using System;
using System.Collections.Generic;
using System.Linq;
using PCUCHardwareProbe.Models;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests.Composition;

/// <summary>按 LibreHardwareMonitor 0.9.6 在 Intel 上的传感器名称和序号模拟，没有在真机上核对过。</summary>
public sealed class IntelCompositionTests
{
    private const string Cpu = "Intel Core i7-14700K";

    private static SensorReading Reading(string type, string name, double value, int index = 0) =>
        new("Cpu", Cpu, type, name, value, index);

    [Fact]
    public void Numbers_performance_and_efficient_cores_across_the_whole_cpu()
    {
        var values = new MetricSampleComposer([]).Compose(
        [
            Reading("Clock", "Bus Speed", 100, 0),
            Reading("Clock", "P-Core #1", 5500, 1),
            Reading("Clock", "P-Core #2", 5300, 2),
            Reading("Clock", "E-Core #1", 4300, 3),
            Reading("Temperature", "P-Core #2", 71, 4),
            Reading("Temperature", "E-Core #1", 60, 5),
            Reading("Voltage", "E-Core #1", 1.1, 3),
            Reading("Load", "CPU Core #1 Thread #1", 0),
            Reading("Load", "CPU Core #1 Thread #2", 50),
            Reading("Load", "CPU Core #2 Thread #1", 100),
            Reading("Load", "CPU Core #2 Thread #2", 10),
            Reading("Load", "CPU Core #3", 20),
            Reading("Load", "CPU Total", 30),
        ]).ToDictionary(sample => sample.Key, sample => sample.Value);

        // 频率和占用取自同一个核心时，才能算出这组有效频率。
        Assert.Equal([5500, 5300, 4300], Cores(values, "clock"));
        Assert.Equal([50, 100, 20], Cores(values, "c0_residency"));
        Assert.Equal([2750, 5300, 860], Cores(values, "effective_clock"));
        Assert.Equal((2750 + 5300 + 860) / 3.0, values["cpu.effective_clock"]);
        Assert.Equal(71, values["cpu.core.1.temp"]);
        Assert.Equal(60, values["cpu.core.2.temp"]);
        Assert.Equal(1.1, values["cpu.core.2.vid"]);
        Assert.Contains("raw.load.cpu_total", values.Keys);
    }

    [Fact]
    public void Maps_cpus_with_only_one_kind_of_core()
    {
        var samples = new MetricSampleComposer([]).Compose(
        [
            Reading("Clock", "CPU Core #1", 4700, 1),
            Reading("Clock", "CPU Core #2", 800, 2),
            Reading("Temperature", "CPU Core #2", 0, 3),
        ]);

        Assert.Equal(4700, samples.Single(sample => sample.Key == "cpu.core.0.clock").Value);
        Assert.Equal("valid", samples.Single(sample => sample.Key == "cpu.core.1.clock").QualityFlag);
        Assert.Equal("unsupported", samples.Single(sample => sample.Key == "cpu.core.1.temp").QualityFlag);
    }

    [Fact]
    public void Reads_power_and_temperature_limits()
    {
        // 单位 1/8 W；PL1 125 W，PL2 253 W，两项都启用。
        var limits = (0x8000UL | (125 * 8)) | ((0x8000UL | (253 * 8)) << 32);
        var reader = new StubMsrReader(new() { [0x606] = 0xA0E03, [0x610] = limits });
        var composer = new MetricSampleComposer([new IntelLimitMetricProvider(reader), new LibreHardwareMonitorPowerMetricProvider()]);

        var values = composer.Compose(
        [
            Reading("Temperature", "P-Core #1", 62, 2),
            Reading("Temperature", "P-Core #1 Distance to TjMax", 38, 9),
            Reading("Power", "CPU Package", 120),
        ]).ToDictionary(sample => sample.Key, sample => sample.Value);

        Assert.Equal(125, values["cpu.pl1.limit"]);
        Assert.Equal(253, values["cpu.pl2.limit"]);
        Assert.Equal(100, values["cpu.temp.limit"]);
        Assert.Equal(120, values["cpu.package.power"]);
    }

    [Theory]
    [InlineData(0xFFFFUL)] // 4095 W，等于不限制
    [InlineData(1000UL)] // 没有启用
    [InlineData(0x8000UL)] // 0 W
    public void Ignores_limits_that_are_off_or_unlimited(ulong half)
    {
        var (sustained, shortTerm) = IntelLimitMetricProvider.ParsePowerLimits(3, half | (half << 32));

        Assert.Null(sustained);
        Assert.Null(shortTerm);
    }

    [Fact]
    public void Never_opens_the_driver_on_other_cpus()
    {
        var provider = new IntelLimitMetricProvider(new ThrowingMsrReader());

        Assert.Empty(provider.GetMetrics([new SensorReading("Cpu", "AMD Ryzen 9 9900X", "Power", "Package", 50)]));
    }

    private static double[] Cores(Dictionary<string, double> values, string metric) =>
        [.. Enumerable.Range(0, 3).Select(core => values[$"cpu.core.{core}.{metric}"])];

    private sealed class StubMsrReader(Dictionary<uint, ulong> values) : IIntelMsrReader
    {
        public bool TryRead(uint register, out ulong value) => values.TryGetValue(register, out value);

        public void Dispose()
        {
        }
    }

    private sealed class ThrowingMsrReader : IIntelMsrReader
    {
        public bool TryRead(uint register, out ulong value) => throw new InvalidOperationException();

        public void Dispose()
        {
        }
    }
}
