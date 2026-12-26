using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class HardwareReaderTests
{
    [Theory]
    [InlineData(double.PositiveInfinity)]
    [InlineData(double.NegativeInfinity)]
    [InlineData(double.NaN)]
    public void Rejects_non_finite_sensor_values(double rawValue)
    {
        var created = HardwareReader.TryCreateSample("CPU Package", "Temperature", rawValue, out var sample);

        Assert.False(created);
        Assert.Null(sample);
    }

    [Fact]
    public void Marks_zero_raw_cpu_temperature_as_invalid_zero()
    {
        var created = HardwareReader.TryCreateSample("Core (Tctl/Tdie)", "Temperature", 0, out var sample);

        Assert.True(created);
        Assert.NotNull(sample);
        Assert.Equal("raw.temperature.core_(tctl_tdie)", sample!.Key);
        Assert.Equal("C", sample.Unit);
        Assert.Equal(0, sample.Value);
        Assert.Equal("invalid_zero", sample.QualityFlag);
    }
}
