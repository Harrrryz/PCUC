using System.Text.Json;
using PCUCHardwareProbe.Services;

if (args.Contains("--check-amd-sdk"))
{
    Environment.ExitCode = (int)AmdRyzenMasterBootstrapLocator.ResolveSamplingState();
    return;
}

if (args.Contains("--bootstrap-amd-sdk"))
{
    Environment.ExitCode = AmdRyzenMasterBootstrapLocator.BootstrapBundledSdk(Console.Error);
    return;
}

if (args.Contains("--read-core-offsets"))
{
    try
    {
        Console.WriteLine(JsonSerializer.Serialize(RyzenCoreOffsetReader.Read()));
    }
    catch (Exception error)
    {
        Console.Error.WriteLine(error.Message);
        Environment.ExitCode = 1;
    }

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

// 计划任务启动的程序优先级偏低，CPU 满载时会一直给别的程序让路而漏读。
try
{
    using var process = System.Diagnostics.Process.GetCurrentProcess();
    process.PriorityClass = System.Diagnostics.ProcessPriorityClass.AboveNormal;
}
catch (System.ComponentModel.Win32Exception error)
{
    Console.Error.WriteLine($"[probe] cannot raise the priority: {error.Message}");
}

// 按固定节奏采样，读取耗时不会累加到间隔里。
using var timer = new PeriodicTimer(TimeSpan.FromMilliseconds(intervalMs));
do
{
    Console.WriteLine(JsonSerializer.Serialize(reader.ReadOnce(), serializerOptions));
}
while (await timer.WaitForNextTickAsync());

static int GetIntervalMs(string[] args)
{
    var intervalIndex = Array.IndexOf(args, "--interval-ms");
    if (intervalIndex >= 0 && intervalIndex + 1 < args.Length && int.TryParse(args[intervalIndex + 1], out var parsed))
    {
        return Math.Max(parsed, 100);
    }

    return 1000;
}
