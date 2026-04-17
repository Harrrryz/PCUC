using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public sealed class AmdRyzenMasterCsvLocatorTests
{
    [Fact]
    public void Build_search_roots_prioritizes_configured_root_and_exe_directory_without_duplicates()
    {
        using var sandbox = new TempDirectory();
        var configuredRoot = sandbox.CreateDirectory("configured");
        var exeDirectory = sandbox.CreateDirectory("packages");
        var localAppData = sandbox.CreateDirectory("local-app-data");
        var amdLocalRoot = Path.Combine(localAppData, "AMD");
        Directory.CreateDirectory(amdLocalRoot);
        var userProfile = sandbox.CreateDirectory("user-profile");
        Directory.CreateDirectory(Path.Combine(userProfile, "Documents"));
        Directory.CreateDirectory(Path.Combine(userProfile, "Desktop"));
        Directory.CreateDirectory(Path.Combine(userProfile, "Downloads"));

        var executablePath = Path.Combine(exeDirectory, "AMDRyzenMasterMonitoringSDK.exe");
        File.WriteAllText(executablePath, string.Empty);

        var roots = AmdRyzenMasterCsvLocator.BuildSearchRoots(
            configuredRoot,
            executablePath,
            localAppData,
            userProfile);

        Assert.Equal(configuredRoot, roots[0]);
        Assert.Equal(exeDirectory, roots[1]);
        Assert.Contains(amdLocalRoot, roots);
        Assert.Contains(Path.Combine(userProfile, "Documents"), roots);
        Assert.Contains(Path.Combine(userProfile, "Desktop"), roots);
        Assert.Contains(Path.Combine(userProfile, "Downloads"), roots);
        Assert.Equal(roots.Count, roots.Distinct(StringComparer.OrdinalIgnoreCase).Count());
    }

    [Fact]
    public void Finds_newest_csv_across_all_candidate_roots()
    {
        using var sandbox = new TempDirectory();
        var olderRoot = sandbox.CreateDirectory("older");
        var newerRoot = sandbox.CreateDirectory("newer");
        var olderCsv = Path.Combine(olderRoot, "older.csv");
        var newerCsv = Path.Combine(newerRoot, "newer.csv");

        File.WriteAllText(olderCsv, "PPT,CPU Temp\n45.5,60\n");
        File.WriteAllText(newerCsv, "PPT,CPU Temp\n88.8,72\n");
        File.SetLastWriteTimeUtc(olderCsv, new DateTime(2026, 4, 17, 6, 0, 0, DateTimeKind.Utc));
        File.SetLastWriteTimeUtc(newerCsv, new DateTime(2026, 4, 17, 6, 5, 0, DateTimeKind.Utc));

        var found = AmdRyzenMasterCsvLocator.TryFindNewestCsv([olderRoot, newerRoot], out var csvPath);

        Assert.True(found);
        Assert.Equal(newerCsv, csvPath);
    }

    [Fact]
    public void Finds_sample_app_directory_and_ignores_bootstrapper_artifacts()
    {
        using var sandbox = new TempDirectory();
        var packagesRoot = sandbox.CreateDirectory("packages");
        var qtRoot = sandbox.CreateDirectory("qt");
        var sdkRoot = sandbox.CreateDirectory("sdk-root");

        File.WriteAllText(Path.Combine(packagesRoot, "AMDRyzenMasterMonitoringSDK.exe"), string.Empty);
        File.WriteAllText(Path.Combine(qtRoot, "Setup.exe"), string.Empty);
        File.WriteAllText(Path.Combine(sdkRoot, "AMDRyzenMasterMonitoringSampleApp.exe"), string.Empty);

        var found = AmdRyzenMasterCsvLocator.TryFindSampleAppDirectory(
            [packagesRoot, qtRoot, sdkRoot],
            out var sampleAppDirectory);

        Assert.True(found);
        Assert.Equal(sdkRoot, sampleAppDirectory);
    }

    [Fact]
    public void Returns_false_when_only_bootstrapper_and_setup_artifacts_exist()
    {
        using var sandbox = new TempDirectory();
        var packagesRoot = sandbox.CreateDirectory("packages");
        var qtRoot = sandbox.CreateDirectory("qt");

        File.WriteAllText(Path.Combine(packagesRoot, "AMDRyzenMasterMonitoringSDK.exe"), string.Empty);
        File.WriteAllText(Path.Combine(qtRoot, "Setup.exe"), string.Empty);

        var found = AmdRyzenMasterCsvLocator.TryFindSampleAppDirectory(
            [packagesRoot, qtRoot],
            out var sampleAppDirectory);

        Assert.False(found);
        Assert.Equal(string.Empty, sampleAppDirectory);
    }

    [Fact]
    public void Sample_app_scan_skips_roots_that_throw_access_errors()
    {
        using var sandbox = new TempDirectory();
        var blockedRoot = sandbox.CreateDirectory("blocked");
        var sdkRoot = sandbox.CreateDirectory("sdk-root");
        var sampleAppPath = Path.Combine(sdkRoot, "AMDRyzenMasterMonitoringSampleApp.exe");
        File.WriteAllText(sampleAppPath, string.Empty);

        var found = AmdRyzenMasterCsvLocator.TryFindSampleAppDirectory(
            [blockedRoot, sdkRoot],
            root => root == blockedRoot
                ? ThrowOnEnumeration<string>()
                : Directory.EnumerateFiles(root, "AMDRyzenMasterMonitoringSampleApp.exe", SearchOption.AllDirectories),
            out var sampleAppDirectory);

        Assert.True(found);
        Assert.Equal(sdkRoot, sampleAppDirectory);
    }

    [Fact]
    public void Csv_scan_skips_roots_that_throw_access_errors()
    {
        using var sandbox = new TempDirectory();
        var blockedRoot = sandbox.CreateDirectory("blocked");
        var newerRoot = sandbox.CreateDirectory("newer");
        var newerCsv = Path.Combine(newerRoot, "newer.csv");
        File.WriteAllText(newerCsv, "PPT,CPU Temp\n88.8,72\n");

        var found = AmdRyzenMasterCsvLocator.TryFindNewestCsv(
            [blockedRoot, newerRoot],
            root => root == blockedRoot
                ? ThrowOnEnumeration<string>()
                : Directory.EnumerateFiles(root, "*.csv", SearchOption.AllDirectories),
            out var csvPath);

        Assert.True(found);
        Assert.Equal(newerCsv, csvPath);
    }

    private sealed class TempDirectory : IDisposable
    {
        private readonly string _path = Path.Combine(
            Path.GetTempPath(),
            "pcuc-ryzen-master-tests",
            Guid.NewGuid().ToString("N"));

        public string CreateDirectory(string name)
        {
            var path = Path.Combine(_path, name);
            Directory.CreateDirectory(path);
            return path;
        }

        public void Dispose()
        {
            if (Directory.Exists(_path))
            {
                Directory.Delete(_path, true);
            }
        }
    }

    private static IEnumerable<T> ThrowOnEnumeration<T>()
    {
        throw new UnauthorizedAccessException("blocked");
#pragma warning disable CS0162
        yield break;
#pragma warning restore CS0162
    }
}
