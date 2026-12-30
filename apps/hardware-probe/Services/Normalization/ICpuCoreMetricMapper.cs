using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

/// <summary>把各厂商的逐核心传感器映射为从 0 开始编号的 <c>cpu.core.N.*</c> 指标。</summary>
public interface ICpuCoreMetricMapper
{
    bool TryMap(SensorReading reading, out string key, out string unit);

    string ResolveQualityFlag(SensorReading reading, string key);
}