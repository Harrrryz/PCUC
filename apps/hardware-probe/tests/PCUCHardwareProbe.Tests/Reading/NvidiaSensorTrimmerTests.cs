using System.Linq;
using LibreHardwareMonitor.Hardware;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class NvidiaSensorTrimmerTests
{
    /// <summary>升级传感器库后如果失败，说明私有字段变了：读取仍然正常，但占用会变高。</summary>
    [Fact]
    public void Matches_the_installed_sensor_library()
    {
        var gpu = typeof(Computer).Assembly.GetTypes().Single(type => type.Name == "NvidiaGpu");

        Assert.True(NvidiaSensorTrimmer.IsSupported(gpu));
    }

    [Fact]
    public void Leaves_other_hardware_alone()
    {
        Assert.False(NvidiaSensorTrimmer.IsSupported(typeof(object)));
    }
}
