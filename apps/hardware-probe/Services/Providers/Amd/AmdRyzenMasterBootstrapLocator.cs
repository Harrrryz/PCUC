using Microsoft.Win32;
using System.Diagnostics;
using System.Security.Principal;

namespace PCUCHardwareProbe.Services;

public enum AmdRyzenMasterBootstrapState
{
    Ready = 0,
    BootstrapRequired = 10,
    BundledAssetsMissing = 11,
    AdministratorRequired = 12,
    BootstrapFailed = 13,
}

public readonly record struct AmdRyzenMasterBootstrapStatus(
    AmdRyzenMasterBootstrapState State,
    string? InstalledSdkRoot = null,
    string? BundledSetupPath = null);

public static class AmdRyzenMasterBootstrapLocator
{
    private const string DriverServiceKeyPath = @"SYSTEM\CurrentControlSet\Services\AMDRyzenMasterDriverV31";
    private const string RegistryInstallationKeyPath = @"HKEY_LOCAL_MACHINE\SOFTWARE\AMD\RyzenMasterMonitoringSDK";
    private const string RegistryInstallationValueName = "InstallationPath";

    public static IReadOnlyList<string> BuildSdkSearchRoots()
    {
        return AmdRyzenMasterSdkLocator.BuildSearchRoots(
            Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_SDK_ROOT"),
            Environment.GetEnvironmentVariable("AMDRMMONITORSDKPATH"),
            ResolveRegistryInstallationPath());
    }

    public static IReadOnlyList<string> BuildBundledSearchRoots(string? configuredAssetRoot = null)
    {
        var roots = new List<string>();
        var appBaseDirectory = AppContext.BaseDirectory;
        var currentDirectory = Directory.GetCurrentDirectory();

        AddDirectoryIfExists(roots, configuredAssetRoot);
        AddDirectoryIfExists(roots, Path.Combine(appBaseDirectory, "vendor", "amd", "ryzen-master-sdk"));
        AddDirectoryIfExists(roots, Path.Combine(currentDirectory, "vendor", "amd", "ryzen-master-sdk"));
        AddDirectoryIfExists(roots, Path.Combine(appBaseDirectory, "vendor", "amd"));
        AddDirectoryIfExists(roots, Path.Combine(currentDirectory, "vendor", "amd"));
        AddDirectoryIfExists(roots, appBaseDirectory);
        AddDirectoryIfExists(roots, currentDirectory);
        AddDirectoryIfExists(roots, @"C:\Qt_Dependancies");
        AddDirectoryIfExists(roots, @"C:\Packages");

        return roots;
    }

    public static AmdRyzenMasterBootstrapStatus ResolveStatus(
        IEnumerable<string> sdkSearchRoots,
        IEnumerable<string> bundledAssetRoots,
        bool driverRegistered)
    {
        if (driverRegistered &&
            AmdRyzenMasterSdkLocator.TryFindPlatformLibrary(sdkSearchRoots, out var platformLibraryPath) &&
            !string.IsNullOrWhiteSpace(platformLibraryPath))
        {
            return new AmdRyzenMasterBootstrapStatus(
                AmdRyzenMasterBootstrapState.Ready,
                ResolveSdkRoot(platformLibraryPath));
        }

        if (TryFindBundledSetupExecutable(bundledAssetRoots, out var setupPath))
        {
            return new AmdRyzenMasterBootstrapStatus(
                AmdRyzenMasterBootstrapState.BootstrapRequired,
                BundledSetupPath: setupPath);
        }

        return new AmdRyzenMasterBootstrapStatus(AmdRyzenMasterBootstrapState.BundledAssetsMissing);
    }

    public static AmdRyzenMasterBootstrapStatus ResolveRuntimeStatus()
    {
        return ResolveStatus(
            BuildSdkSearchRoots(),
            BuildBundledSearchRoots(Environment.GetEnvironmentVariable("PCUC_RYZEN_MASTER_BUNDLED_ASSET_ROOT")),
            IsDriverRegistered());
    }

    public static AmdRyzenMasterBootstrapState ResolveSamplingState()
    {
        return ResolveSamplingState(ResolveRuntimeStatus().State, IsRunningAsAdministrator());
    }

    public static AmdRyzenMasterBootstrapState ResolveSamplingState(
        AmdRyzenMasterBootstrapState installState,
        bool isAdministrator)
    {
        return installState == AmdRyzenMasterBootstrapState.Ready && !isAdministrator
            ? AmdRyzenMasterBootstrapState.AdministratorRequired
            : installState;
    }

    public static bool TryFindBundledSetupExecutable(IEnumerable<string> roots, out string? setupPath)
    {
        foreach (var root in roots.Where(Directory.Exists))
        {
            foreach (var candidate in BuildBundledSetupCandidates(root))
            {
                if (File.Exists(candidate))
                {
                    setupPath = candidate;
                    return true;
                }
            }
        }

        setupPath = null;
        return false;
    }

    public static bool IsDriverRegistered()
    {
        if (!OperatingSystem.IsWindows())
        {
            return false;
        }

        using var serviceKey = Registry.LocalMachine.OpenSubKey(DriverServiceKeyPath);
        return serviceKey is not null;
    }

    public static int BootstrapBundledSdk(TextWriter errorWriter)
    {
        if (!OperatingSystem.IsWindows())
        {
            return 0;
        }

        var status = ResolveRuntimeStatus();
        if (status.State == AmdRyzenMasterBootstrapState.Ready)
        {
            return 0;
        }

        if (status.State == AmdRyzenMasterBootstrapState.BundledAssetsMissing)
        {
            errorWriter.WriteLine("bundled AMD Ryzen Master SDK assets are missing");
            return (int)AmdRyzenMasterBootstrapState.BundledAssetsMissing;
        }

        if (!IsRunningAsAdministrator())
        {
            errorWriter.WriteLine("AMD Ryzen Master SDK bootstrap requires administrator privileges");
            return (int)AmdRyzenMasterBootstrapState.AdministratorRequired;
        }

        var setupPath = status.BundledSetupPath!;
        using var process = Process.Start(new ProcessStartInfo
        {
            FileName = setupPath,
            WorkingDirectory = Path.GetDirectoryName(setupPath),
            UseShellExecute = true,
        });

        process?.WaitForExit();

        var postInstallStatus = ResolveRuntimeStatus();
        if (postInstallStatus.State == AmdRyzenMasterBootstrapState.Ready)
        {
            return 0;
        }

        errorWriter.WriteLine("AMD Ryzen Master SDK bootstrap did not produce a usable Platform.dll + driver state");
        return (int)AmdRyzenMasterBootstrapState.BootstrapFailed;
    }

    private static string? ResolveRegistryInstallationPath()
    {
        if (!OperatingSystem.IsWindows())
        {
            return null;
        }

        return Registry.GetValue(
            RegistryInstallationKeyPath,
            RegistryInstallationValueName,
            null) as string;
    }

    private static bool IsRunningAsAdministrator()
    {
        if (!OperatingSystem.IsWindows())
        {
            return false;
        }

        using var identity = WindowsIdentity.GetCurrent();
        var principal = new WindowsPrincipal(identity);
        return principal.IsInRole(WindowsBuiltInRole.Administrator);
    }

    private static IEnumerable<string> BuildBundledSetupCandidates(string root)
    {
        yield return Path.Combine(root, "Setup.exe");
        yield return Path.Combine(root, "Qt_Dependancies", "Setup.exe");
    }

    private static string? ResolveSdkRoot(string platformLibraryPath)
    {
        var directory = Path.GetDirectoryName(platformLibraryPath);
        if (string.IsNullOrWhiteSpace(directory))
        {
            return null;
        }

        var directoryName = Path.GetFileName(directory);
        if (string.Equals(directoryName, "bin", StringComparison.OrdinalIgnoreCase))
        {
            return Directory.GetParent(directory)?.FullName;
        }

        return directory;
    }

    private static void AddDirectoryIfExists(ICollection<string> roots, string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !Directory.Exists(path))
        {
            return;
        }

        if (roots.Contains(path, StringComparer.OrdinalIgnoreCase))
        {
            return;
        }

        roots.Add(path);
    }
}
