namespace PCUCHardwareProbe.Services;

public sealed class ChainedAmdRyzenMasterAccessor(IEnumerable<IAmdRyzenMasterAccessor> accessors) : IAmdRyzenMasterAccessor, IDisposable
{
    private readonly IReadOnlyList<IAmdRyzenMasterAccessor> _accessors = accessors.ToArray();

    public void Dispose()
    {
        foreach (var accessor in _accessors.OfType<IDisposable>())
        {
            accessor.Dispose();
        }
    }

    public bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot)
    {
        foreach (var accessor in _accessors)
        {
            if (accessor.TryReadCurrentSnapshot(out currentSnapshot))
            {
                return true;
            }
        }

        currentSnapshot = default;
        return false;
    }
}
