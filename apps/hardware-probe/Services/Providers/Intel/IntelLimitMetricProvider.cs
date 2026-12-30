using LibreHardwareMonitor.PawnIo;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

/// <summary>读取 Intel 的功耗上限（PL1、PL2）和温度上限（TjMax）。</summary>
public sealed class IntelLimitMetricProvider(IIntelMsrReader? reader = null) : IPowerMetricProvider, IDisposable
{
    private const uint PowerUnitMsr = 0x606;
    private const uint PackagePowerLimitMsr = 0x610;
    private const string TjMaxDistanceSuffix = " Distance to TjMax";
    /// <summary>主板设成不限制时，会写入几千瓦这样的数值。</summary>
    private const double UnlimitedWatts = 1000;

    private readonly IIntelMsrReader _reader = reader ?? new PawnIoMsrReader();

    public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
    {
        var cpuReadings = readings.Where(IntelCoreMetricMapper.IsIntelCpu).ToList();
        if (cpuReadings.Count == 0)
        {
            yield break;
        }

        if (_reader.TryRead(PowerUnitMsr, out var units) && _reader.TryRead(PackagePowerLimitMsr, out var limits))
        {
            var (sustained, shortTerm) = ParsePowerLimits(units, limits);
            if (sustained is { } pl1)
            {
                yield return Limit("cpu.pl1.limit", pl1, "W");
            }

            if (shortTerm is { } pl2)
            {
                yield return Limit("cpu.pl2.limit", pl2, "W");
            }
        }

        if (ReadTjMax(cpuReadings) is { } tjMax)
        {
            yield return Limit("cpu.temp.limit", tjMax, "C");
        }
    }

    /// <summary>低 32 位是持续功耗（PL1），高 32 位是短时功耗（PL2）；没有启用或不限制时为空。</summary>
    public static (double? Sustained, double? ShortTerm) ParsePowerLimits(ulong units, ulong limits)
    {
        var watts = 1.0 / (1 << (int)(units & 0xF));
        return (Parse((uint)limits, watts), Parse((uint)(limits >> 32), watts));
    }

    public void Dispose() => _reader.Dispose();

    private static double? Parse(uint half, double wattsPerUnit)
    {
        var isEnabled = (half & 0x8000) != 0;
        var watts = (half & 0x7FFF) * wattsPerUnit;
        return isEnabled && watts is > 0 and < UnlimitedWatts ? watts : null;
    }

    /// <summary>传感器给出的是离上限还差多少，加上当时的温度就是上限。</summary>
    private static double? ReadTjMax(List<SensorReading> readings)
    {
        var temperatures = readings.Where(reading => reading.SensorType == "Temperature").ToList();
        foreach (var distance in temperatures.Where(reading => reading.SensorName.EndsWith(TjMaxDistanceSuffix, StringComparison.Ordinal)))
        {
            var core = distance.SensorName[..^TjMaxDistanceSuffix.Length];
            if (temperatures.Find(reading => reading.SensorName == core && reading.Value > 0) is { } temperature)
            {
                return temperature.Value + distance.Value;
            }
        }

        return null;
    }

    private static PowerMetricResult Limit(string key, double value, string unit) =>
        new(null, new MetricSample(key, value, unit, MetricQualityFlags.Valid));

    private sealed class PawnIoMsrReader : IIntelMsrReader
    {
        private readonly Lazy<IntelMsr?> _msr = new(Open);

        public bool TryRead(uint register, out ulong value)
        {
            value = 0;
            return _msr.Value?.ReadMsr(register, out value) == true;
        }

        public void Dispose()
        {
            if (_msr.IsValueCreated)
            {
                _msr.Value?.Close();
            }
        }

        private static IntelMsr? Open()
        {
            try
            {
                return new IntelMsr();
            }
            catch (Exception error)
            {
                Console.Error.WriteLine($"[probe] Intel power limits not available: {error.Message}");
                return null;
            }
        }
    }
}

public interface IIntelMsrReader : IDisposable
{
    bool TryRead(uint register, out ulong value);
}