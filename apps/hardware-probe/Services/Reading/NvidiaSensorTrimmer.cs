using System.Reflection;
using LibreHardwareMonitor.Hardware;

namespace PCUCHardwareProbe.Services;

/// <summary>
/// 读一次 NVIDIA 显卡，四分之三的 CPU 时间花在两类没有用到的数据上：功耗占上限的百分比，
/// 和各个 D3D 引擎的占用（每个软件的显卡占用由录制器另外读取）。
/// 传感器库没有提供开关，只能改它的私有字段；库升级后字段变了，就照旧全部读取。
/// </summary>
public static class NvidiaSensorTrimmer
{
    private const BindingFlags PrivateInstance = BindingFlags.Instance | BindingFlags.NonPublic;

    /// <summary>字段为空时，库会跳过对应的读取。</summary>
    private static readonly string[] SwitchFields = ["_powers", "_d3dDeviceId"];

    /// <summary>不再更新的传感器要停用，否则会一直报告最后一次的读数。</summary>
    private static readonly string[] SensorFields =
        ["_powers", "_gpuNodeUsage", "_gpuDedicatedMemoryUsage", "_gpuSharedMemoryUsage"];

    public static void Trim(IHardware hardware)
    {
        var type = hardware.GetType();
        if (hardware.HardwareType != HardwareType.GpuNvidia || !IsSupported(type))
        {
            return;
        }

        var deactivate = FindDeactivateMethod(type)!;
        foreach (var sensor in SensorFields.SelectMany(name => ReadSensors(FindField(type, name)!.GetValue(hardware))))
        {
            deactivate.Invoke(hardware, [sensor]);
        }

        foreach (var name in SwitchFields)
        {
            FindField(type, name)!.SetValue(hardware, null);
        }
    }

    public static bool IsSupported(Type type)
    {
        return FindDeactivateMethod(type) is not null &&
            SwitchFields.Concat(SensorFields).All(name => FindField(type, name) is not null);
    }

    private static IEnumerable<ISensor> ReadSensors(object? value)
    {
        return value switch
        {
            ISensor sensor => [sensor],
            IEnumerable<ISensor?> sensors => sensors.OfType<ISensor>(),
            _ => [],
        };
    }

    private static FieldInfo? FindField(Type type, string name)
    {
        return type.GetField(name, PrivateInstance);
    }

    private static MethodInfo? FindDeactivateMethod(Type type)
    {
        return type.GetMethod("DeactivateSensor", PrivateInstance, [typeof(ISensor)]);
    }
}
