using System.Text.Json.Serialization;

namespace PCUCHardwareProbe.Models;

public sealed record MetricSample(
    [property: JsonPropertyName("key")] string Key,
    [property: JsonPropertyName("value")] double Value,
    [property: JsonPropertyName("unit")] string Unit
);

public sealed record ProbeEnvelope(
    [property: JsonPropertyName("timestamp_utc")] string TimestampUtc,
    [property: JsonPropertyName("source")] string Source,
    [property: JsonPropertyName("samples")] IReadOnlyList<MetricSample> Samples
);
