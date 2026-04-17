namespace PCUCHardwareProbe.Services;

public static class AmdRyzenMasterCsvLocator
{
    private const string SampleAppFileName = "AMDRyzenMasterMonitoringSampleApp.exe";

    public static IReadOnlyList<string> BuildSearchRoots(
        string? configuredCsvRoot,
        string? configuredExecutablePath,
        string localAppDataPath,
        string userProfilePath)
    {
        var roots = new List<string>();

        AddDirectoryIfExists(roots, configuredCsvRoot);

        if (!string.IsNullOrWhiteSpace(configuredExecutablePath))
        {
            AddDirectoryIfExists(roots, Path.GetDirectoryName(configuredExecutablePath));
        }

        AddDirectoryIfExists(roots, @"C:\Packages");
        AddDirectoryIfExists(roots, @"C:\Qt_Dependancies");
        AddDirectoryIfExists(roots, Path.Combine(localAppDataPath, "AMD"));
        AddDirectoryIfExists(roots, userProfilePath);
        AddDirectoryIfExists(roots, Path.Combine(userProfilePath, "Documents"));
        AddDirectoryIfExists(roots, Path.Combine(userProfilePath, "Desktop"));
        AddDirectoryIfExists(roots, Path.Combine(userProfilePath, "Downloads"));

        return roots;
    }

    public static bool TryFindSampleAppDirectory(IEnumerable<string> roots, out string sampleAppDirectory)
    {
        return TryFindSampleAppDirectory(
            roots,
            root => Directory.EnumerateFiles(root, SampleAppFileName, SearchOption.AllDirectories),
            out sampleAppDirectory);
    }

    public static bool TryFindSampleAppDirectory(
        IEnumerable<string> roots,
        Func<string, IEnumerable<string>> enumerateFiles,
        out string sampleAppDirectory)
    {
        sampleAppDirectory = string.Empty;

        var sampleAppFile = roots
            .Where(Directory.Exists)
            .SelectMany(root => SafeEnumerateFiles(root, enumerateFiles))
            .Select(path => new FileInfo(path))
            .OrderByDescending(file => file.LastWriteTimeUtc)
            .FirstOrDefault();

        if (sampleAppFile?.DirectoryName is null)
        {
            return false;
        }

        sampleAppDirectory = sampleAppFile.DirectoryName;
        return true;
    }

    public static bool TryFindNewestCsv(IEnumerable<string> roots, out string csvPath)
    {
        return TryFindNewestCsv(
            roots,
            root => Directory.EnumerateFiles(root, "*.csv", SearchOption.AllDirectories),
            out csvPath);
    }

    public static bool TryFindNewestCsv(
        IEnumerable<string> roots,
        Func<string, IEnumerable<string>> enumerateFiles,
        out string csvPath)
    {
        csvPath = string.Empty;

        var newestCsv = roots
            .Where(Directory.Exists)
            .SelectMany(root => SafeEnumerateFiles(root, enumerateFiles))
            .Select(path => new FileInfo(path))
            .OrderByDescending(file => file.LastWriteTimeUtc)
            .FirstOrDefault();

        if (newestCsv is null)
        {
            return false;
        }

        csvPath = newestCsv.FullName;
        return true;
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

    private static IEnumerable<string> SafeEnumerateFiles(string root, Func<string, IEnumerable<string>> enumerateFiles)
    {
        try
        {
            return enumerateFiles(root).ToArray();
        }
        catch (UnauthorizedAccessException)
        {
            return [];
        }
        catch (IOException)
        {
            return [];
        }
    }
}
