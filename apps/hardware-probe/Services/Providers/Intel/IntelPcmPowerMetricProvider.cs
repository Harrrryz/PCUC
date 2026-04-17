using System.Net.Http.Headers;
using System.Text.Json;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class IntelPcmPowerMetricProvider(IIntelPcmAccessor? accessor = null) : IPowerMetricProvider
{
    private readonly IIntelPcmAccessor _accessor = accessor ?? new RuntimeIntelPcmAccessor();

    public IEnumerable<PowerMetricResult> GetMetrics(IReadOnlyList<SensorReading> readings)
    {
        if (!ContainsIntelCpu(readings) || !_accessor.TryReadCurrentSnapshot(out var snapshot))
        {
            yield break;
        }

        var emitsPackagePower = TryComputePackagePowerWatts(snapshot, out var packagePowerWatts);
        var emitsActiveAverageClock = TryConvertHertzToMhz(snapshot.CpuActiveAverageFrequencyHertz, out var activeAverageClockMhz);
        var emitsThermalHeadroom = IsNonNegativeFiniteMetric(snapshot.PackageThermalHeadroomCelsius);

        foreach (var reading in readings.Where(reading => emitsPackagePower && IsCpuPackagePowerReading(reading)))
        {
            yield return new PowerMetricResult(reading, null);
        }

        if (emitsPackagePower)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("cpu.package.power", packagePowerWatts, "W", MetricQualityFlags.Valid));
        }

        if (emitsActiveAverageClock)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample("raw.clock.cpu_active_average", activeAverageClockMhz, "MHz", MetricQualityFlags.Valid));
        }

        if (emitsThermalHeadroom)
        {
            yield return new PowerMetricResult(
                null,
                new MetricSample(
                    "raw.temperature.cpu_package_thermal_headroom",
                    snapshot.PackageThermalHeadroomCelsius!.Value,
                    "C",
                    MetricQualityFlags.Valid));
        }
    }

    private static bool ContainsIntelCpu(IEnumerable<SensorReading> readings)
    {
        return readings.Any(reading =>
            reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase) &&
            reading.HardwareName.Contains("Intel", StringComparison.OrdinalIgnoreCase));
    }

    private static bool IsCpuPackagePowerReading(SensorReading reading)
    {
        return reading.HardwareType.StartsWith("Cpu", StringComparison.OrdinalIgnoreCase) &&
            string.Equals(reading.SensorType, "Power", StringComparison.OrdinalIgnoreCase) &&
            (string.Equals(reading.SensorName, "CPU Package", StringComparison.OrdinalIgnoreCase) ||
             string.Equals(reading.SensorName, "Package", StringComparison.OrdinalIgnoreCase));
    }

    private static bool TryComputePackagePowerWatts(IntelPcmSnapshot snapshot, out double packagePowerWatts)
    {
        packagePowerWatts = 0;
        if (!IsPositiveFiniteMetric(snapshot.PackageEnergyJoules) || !IsPositiveFiniteMetric(snapshot.IntervalMicroseconds))
        {
            return false;
        }

        var intervalSeconds = snapshot.IntervalMicroseconds!.Value / 1_000_000d;
        if (!IsPositiveFiniteMetric(intervalSeconds))
        {
            return false;
        }

        var watts = snapshot.PackageEnergyJoules!.Value / intervalSeconds;
        if (!IsPositiveFiniteMetric(watts))
        {
            return false;
        }

        packagePowerWatts = watts;
        return true;
    }

    private static bool TryConvertHertzToMhz(double? hertz, out double mhz)
    {
        mhz = 0;
        if (!IsPositiveFiniteMetric(hertz))
        {
            return false;
        }

        mhz = hertz!.Value / 1_000_000d;
        return IsPositiveFiniteMetric(mhz);
    }

    private static bool IsPositiveFiniteMetric(double value)
    {
        return value > 0 && double.IsFinite(value);
    }

    private static bool IsPositiveFiniteMetric(double? value)
    {
        return value is double metricValue && IsPositiveFiniteMetric(metricValue);
    }

    private static bool IsNonNegativeFiniteMetric(double? value)
    {
        return value is double metricValue && metricValue >= 0 && double.IsFinite(metricValue);
    }

    private sealed class RuntimeIntelPcmAccessor : IIntelPcmAccessor
    {
        private static readonly HttpClient HttpClient = CreateHttpClient();

        public bool TryReadCurrentSnapshot(out IntelPcmSnapshot currentSnapshot)
        {
            currentSnapshot = default;
            if (!OperatingSystem.IsWindows())
            {
                return false;
            }

            if (!Uri.TryCreate(ResolveEndpoint(), UriKind.Absolute, out var endpoint))
            {
                return false;
            }

            try
            {
                using var request = new HttpRequestMessage(HttpMethod.Get, endpoint);
                request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));

                using var cts = new CancellationTokenSource(TimeSpan.FromMilliseconds(500));
                using var response = HttpClient.Send(request, cts.Token);
                if (!response.IsSuccessStatusCode)
                {
                    return false;
                }

                var payload = response.Content.ReadAsStringAsync(cts.Token).GetAwaiter().GetResult();
                if (!IntelPcmJsonSnapshotParser.TryParse(payload, out var snapshot))
                {
                    return false;
                }

                currentSnapshot = snapshot;
                return true;
            }
            catch (HttpRequestException)
            {
                return false;
            }
            catch (TaskCanceledException)
            {
                return false;
            }
            catch (InvalidOperationException)
            {
                return false;
            }
        }

        private static string ResolveEndpoint()
        {
            return Environment.GetEnvironmentVariable("PCUC_INTEL_PCM_URL")?.Trim() switch
            {
                { Length: > 0 } configuredEndpoint => configuredEndpoint,
                _ => "http://127.0.0.1:9738/",
            };
        }

        private static HttpClient CreateHttpClient()
        {
            return new HttpClient
            {
                Timeout = TimeSpan.FromMilliseconds(500),
            };
        }
    }
}

public interface IIntelPcmAccessor
{
    bool TryReadCurrentSnapshot(out IntelPcmSnapshot currentSnapshot);
}

public readonly record struct IntelPcmSnapshot(
    double? PackageEnergyJoules = null,
    double? IntervalMicroseconds = null,
    double? CpuActiveAverageFrequencyHertz = null,
    double? PackageThermalHeadroomCelsius = null);

public static class IntelPcmJsonSnapshotParser
{
    public static bool TryParse(string json, out IntelPcmSnapshot snapshot)
    {
        snapshot = default;
        if (string.IsNullOrWhiteSpace(json))
        {
            return false;
        }

        try
        {
            using var document = JsonDocument.Parse(json);
            return TryParse(document.RootElement, out snapshot);
        }
        catch (JsonException)
        {
            return false;
        }
    }

    private static bool TryParse(JsonElement root, out IntelPcmSnapshot snapshot)
    {
        snapshot = new IntelPcmSnapshot(
            PackageEnergyJoules: TryReadFiniteDouble(root, "Uncore Aggregate", "Uncore Counters", "Package Joules Consumed"),
            IntervalMicroseconds: TryReadFiniteDouble(root, "Interval us"),
            CpuActiveAverageFrequencyHertz: TryReadFiniteDouble(root, "Core Aggregate", "Core Counters", "Core Frequency"),
            PackageThermalHeadroomCelsius: TryReadFiniteDouble(root, "Core Aggregate", "Energy Counters", "Thermal Headroom"));

        return snapshot.PackageEnergyJoules is not null ||
            snapshot.IntervalMicroseconds is not null ||
            snapshot.CpuActiveAverageFrequencyHertz is not null ||
            snapshot.PackageThermalHeadroomCelsius is not null;
    }

    private static double? TryReadFiniteDouble(JsonElement root, params string[] path)
    {
        var current = root;
        foreach (var segment in path)
        {
            if (current.ValueKind != JsonValueKind.Object || !current.TryGetProperty(segment, out current))
            {
                return null;
            }
        }

        return current.ValueKind == JsonValueKind.Number &&
            current.TryGetDouble(out var parsedValue) &&
            double.IsFinite(parsedValue)
            ? parsedValue
            : null;
    }
}
