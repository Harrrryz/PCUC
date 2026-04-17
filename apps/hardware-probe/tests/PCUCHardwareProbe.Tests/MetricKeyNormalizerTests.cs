using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class MetricKeyNormalizerTests
{
    [Theory]
    [InlineData("CPU Package", "Temperature", "cpu.package.temp", "C")]
    [InlineData("Core Effective Clocks", "Clock", "cpu.effective_clock", "MHz")]
    [InlineData("GPU Core", "Load", "gpu.load", "Percent")]
    public void Maps_known_sensor_names(string sensorName, string sensorType, string expectedKey, string expectedUnit)
    {
        var result = MetricKeyNormalizer.Normalize(sensorName, sensorType);
        Assert.Equal(expectedKey, result.Key);
        Assert.Equal(expectedUnit, result.Unit);
    }
}
