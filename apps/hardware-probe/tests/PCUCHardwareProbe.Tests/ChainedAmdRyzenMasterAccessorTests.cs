using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public sealed class ChainedAmdRyzenMasterAccessorTests
{
    [Fact]
    public void Uses_first_successful_accessor_and_does_not_call_fallback()
    {
        var preferred = new RecordingAccessor(new AmdRyzenMasterSnapshot(42.5));
        var fallback = new RecordingAccessor(new AmdRyzenMasterSnapshot(12.0));
        var accessor = new ChainedAmdRyzenMasterAccessor([preferred, fallback]);

        var found = accessor.TryReadCurrentSnapshot(out var snapshot);

        Assert.True(found);
        Assert.Equal(42.5, snapshot.PptWatts);
        Assert.Equal(1, preferred.CallCount);
        Assert.Equal(0, fallback.CallCount);
    }

    [Fact]
    public void Falls_back_when_preferred_accessor_has_no_snapshot()
    {
        var preferred = new RecordingAccessor(null);
        var fallback = new RecordingAccessor(new AmdRyzenMasterSnapshot(77.7));
        var accessor = new ChainedAmdRyzenMasterAccessor([preferred, fallback]);

        var found = accessor.TryReadCurrentSnapshot(out var snapshot);

        Assert.True(found);
        Assert.Equal(77.7, snapshot.PptWatts);
        Assert.Equal(1, preferred.CallCount);
        Assert.Equal(1, fallback.CallCount);
    }

    private sealed class RecordingAccessor(AmdRyzenMasterSnapshot? snapshot) : IAmdRyzenMasterAccessor
    {
        public int CallCount { get; private set; }

        public bool TryReadCurrentSnapshot(out AmdRyzenMasterSnapshot currentSnapshot)
        {
            CallCount++;

            if (snapshot is null)
            {
                currentSnapshot = default;
                return false;
            }

            currentSnapshot = snapshot.Value;
            return true;
        }
    }
}
