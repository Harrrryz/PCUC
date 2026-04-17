using System.Text.Json;
using PCUCHardwareProbe.Services;

if (args.Contains("--check-amd-sdk"))
{
    Environment.ExitCode = (int)AmdRyzenMasterBootstrapLocator.ResolveRuntimeStatus().State;
    return;
}

if (args.Contains("--bootstrap-amd-sdk"))
{
    Environment.ExitCode = AmdRyzenMasterBootstrapLocator.BootstrapBundledSdk(Console.Error);
    return;
}

var once = args.Contains("--once");
var intervalMs = GetIntervalMs(args);
var serializerOptions = new JsonSerializerOptions
{
    WriteIndented = false,
};

using var reader = new HardwareReader();

if (once)
{
    Console.WriteLine(JsonSerializer.Serialize(reader.ReadOnce(), serializerOptions));
    return;
}

while (true)
{
    Console.WriteLine(JsonSerializer.Serialize(reader.ReadOnce(), serializerOptions));
    await Task.Delay(intervalMs);
}

static int GetIntervalMs(string[] args)
{
    var intervalIndex = Array.IndexOf(args, "--interval-ms");
    if (intervalIndex >= 0 && intervalIndex + 1 < args.Length && int.TryParse(args[intervalIndex + 1], out var parsed))
    {
        return Math.Max(parsed, 100);
    }

    return 1000;
}
