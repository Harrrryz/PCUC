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
}
