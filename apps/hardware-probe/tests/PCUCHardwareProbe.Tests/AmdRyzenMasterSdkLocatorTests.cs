using System;
using System.IO;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public sealed class AmdRyzenMasterSdkLocatorTests : IDisposable
{
    private readonly string _tempRoot = Path.Combine(Path.GetTempPath(), $"pcuc-rm-sdk-locator-{Guid.NewGuid():N}");

    public AmdRyzenMasterSdkLocatorTests()
    {
        Directory.CreateDirectory(_tempRoot);
    }

    [Fact]
    public void Finds_platform_dll_under_sdk_bin_directory()
    {
        var sdkRoot = Path.Combine(_tempRoot, "sdk");
        var binDirectory = Path.Combine(sdkRoot, "bin");
        Directory.CreateDirectory(binDirectory);

        var expectedPath = Path.Combine(binDirectory, "Platform.dll");
        File.WriteAllText(expectedPath, "stub");

        var found = AmdRyzenMasterSdkLocator.TryFindPlatformLibrary([sdkRoot], out var actualPath);

        Assert.True(found);
        Assert.Equal(expectedPath, actualPath);
    }

    [Fact]
    public void Returns_false_when_roots_do_not_contain_platform_dll()
    {
        var sdkRoot = Path.Combine(_tempRoot, "sdk");
        Directory.CreateDirectory(Path.Combine(sdkRoot, "bin"));

        var found = AmdRyzenMasterSdkLocator.TryFindPlatformLibrary([sdkRoot], out var actualPath);

        Assert.False(found);
        Assert.Null(actualPath);
    }

    public void Dispose()
    {
        if (Directory.Exists(_tempRoot))
        {
            Directory.Delete(_tempRoot, recursive: true);
        }
    }
}
