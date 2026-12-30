namespace PCUCHardwareProbe.Models;

public sealed record SensorReading(
    string HardwareType,
    string HardwareName,
    string SensorType,
    string SensorName,
    double Value,
    int Index = 0
);
