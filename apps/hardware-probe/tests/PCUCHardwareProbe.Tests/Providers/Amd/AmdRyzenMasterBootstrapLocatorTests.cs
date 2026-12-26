using System;
using System.IO;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public sealed class AmdRyzenMasterBootstrapLocatorTests : IDisposable
{
    private readonly string _tempRoot = Path.Combine(Path.GetTempPath(), $"pcuc-rm-bootstrap-locator-{Guid.NewGuid():N}");

    public AmdRyzenMasterBootstrapLocatorTests()
    {
        Directory.CreateDirectory(_tempRoot);
    }

    [Fact]
    public void Finds_bundled_setup_executable_under_qt_dependancies_directory()
    {
        var bundleRoot = Path.Combine(_tempRoot, "vendor", "amd", "ryzen-master-sdk");
        var qtDependenciesDirectory = Path.Combine(bundleRoot, "Qt_Dependancies");
        Directory.CreateDirectory(qtDependenciesDirectory);

        var expectedPath = Path.Combine(qtDependenciesDirectory, "Setup.exe");
        File.WriteAllText(expectedPath, "stub");

        var found = AmdRyzenMasterBootstrapLocator.TryFindBundledSetupExecutable([bundleRoot], out var actualPath);

        Assert.True(found);
        Assert.Equal(expectedPath, actualPath);
    }

    [Fact]
    public void Resolves_ready_when_sdk_and_driver_are_present()
    {
        var sdkRoot = Path.Combine(_tempRoot, "sdk");
        var binDirectory = Path.Combine(sdkRoot, "bin");
        Directory.CreateDirectory(binDirectory);
        File.WriteAllText(Path.Combine(binDirectory, "Platform.dll"), "stub");

        var status = AmdRyzenMasterBootstrapLocator.ResolveStatus(
            sdkSearchRoots: [sdkRoot],
            bundledAssetRoots: [],
            driverRegistered: true);

        Assert.Equal(AmdRyzenMasterBootstrapState.Ready, status.State);
        Assert.Equal(sdkRoot, status.InstalledSdkRoot);
        Assert.Null(status.BundledSetupPath);
    }

    [Fact]
    public void Resolves_bootstrap_required_when_sdk_is_missing_but_bundled_setup_exists()
    {
        var bundleRoot = Path.Combine(_tempRoot, "bundle");
        Directory.CreateDirectory(Path.Combine(bundleRoot, "Qt_Dependancies"));
        var bundledSetupPath = Path.Combine(bundleRoot, "Qt_Dependancies", "Setup.exe");
        File.WriteAllText(bundledSetupPath, "stub");

        var status = AmdRyzenMasterBootstrapLocator.ResolveStatus(
            sdkSearchRoots: [],
            bundledAssetRoots: [bundleRoot],
            driverRegistered: false);

        Assert.Equal(AmdRyzenMasterBootstrapState.BootstrapRequired, status.State);
        Assert.Null(status.InstalledSdkRoot);
        Assert.Equal(bundledSetupPath, status.BundledSetupPath);
    }

    [Fact]
    public void Resolves_bundled_assets_missing_when_sdk_is_missing_and_no_setup_is_present()
    {
        var status = AmdRyzenMasterBootstrapLocator.ResolveStatus(
            sdkSearchRoots: [],
            bundledAssetRoots: [_tempRoot],
            driverRegistered: false);

        Assert.Equal(AmdRyzenMasterBootstrapState.BundledAssetsMissing, status.State);
        Assert.Null(status.InstalledSdkRoot);
        Assert.Null(status.BundledSetupPath);
    }

    [Theory]
    [InlineData(AmdRyzenMasterBootstrapState.Ready, true, AmdRyzenMasterBootstrapState.Ready)]
    [InlineData(AmdRyzenMasterBootstrapState.Ready, false, AmdRyzenMasterBootstrapState.AdministratorRequired)]
    [InlineData(AmdRyzenMasterBootstrapState.BootstrapRequired, false, AmdRyzenMasterBootstrapState.BootstrapRequired)]
    [InlineData(AmdRyzenMasterBootstrapState.BundledAssetsMissing, false, AmdRyzenMasterBootstrapState.BundledAssetsMissing)]
    public void Requires_administrator_only_when_sdk_is_otherwise_ready(
        AmdRyzenMasterBootstrapState installState,
        bool isAdministrator,
        AmdRyzenMasterBootstrapState expected)
    {
        Assert.Equal(expected, AmdRyzenMasterBootstrapLocator.ResolveSamplingState(installState, isAdministrator));
    }

    public void Dispose()
    {
        if (Directory.Exists(_tempRoot))
        {
            Directory.Delete(_tempRoot, recursive: true);
        }
    }
}
