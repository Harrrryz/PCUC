namespace PCUCHardwareProbe.Services;

public static class AmdRyzenMasterSdkLocator
{
    private const string PlatformLibraryName = "Platform.dll";

    public static IReadOnlyList<string> BuildSearchRoots(
        string? configuredSdkRoot,
        string? machineSdkRoot,
        string? registrySdkRoot)
    {
        var roots = new List<string>();

        AddDirectoryIfExists(roots, configuredSdkRoot);
        AddDirectoryIfExists(roots, machineSdkRoot);
        AddDirectoryIfExists(roots, registrySdkRoot);
        AddDirectoryIfExists(roots, @"C:\Program Files\AMD\RyzenMasterMonitoringSDK");

        return roots;
    }

    public static bool TryFindPlatformLibrary(IEnumerable<string> roots, out string? platformLibraryPath)
    {
        foreach (var root in roots.Where(Directory.Exists))
        {
            foreach (var candidate in BuildCandidatePaths(root))
            {
                if (File.Exists(candidate))
                {
                    platformLibraryPath = candidate;
                    return true;
                }
            }
        }

        platformLibraryPath = null;
        return false;
    }

    private static IEnumerable<string> BuildCandidatePaths(string root)
    {
        yield return Path.Combine(root, PlatformLibraryName);
        yield return Path.Combine(root, "bin", PlatformLibraryName);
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
