using System.Linq;
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public sealed class RyzenCoreOffsetReaderTests
{
    [Fact]
    public void Skips_disabled_slots_and_keeps_physical_positions()
    {
        // 9900X 每个 CCD 屏蔽 2 个核心。
        var slots = RyzenCoreOffsetReader.ReadSlots(mask =>
        {
            var slot = (mask >> 20) & 0xF;
            return slot is 4 or 5 ? null : mask >> 28 == 0 ? -25 : -30;
        });

        Assert.Equal(12, slots.Count);
        Assert.Equal([0u, 1u, 2u, 3u, 6u, 7u], slots.Where(slot => slot.Ccd == 1).Select(slot => slot.Slot));
        Assert.All(slots, slot => Assert.Equal(slot.Ccd == 0 ? -25 : -30, slot.Offset));
    }

    [Fact]
    public void Addresses_each_core_by_ccd_and_slot()
    {
        var masks = new System.Collections.Generic.List<uint>();
        RyzenCoreOffsetReader.ReadSlots(mask =>
        {
            masks.Add(mask);
            return null;
        });

        Assert.Equal(16, masks.Count);
        Assert.Equal(0x0010_0000u, masks[1]);
        Assert.Equal(0x1070_0000u, masks[15]);
    }
}
