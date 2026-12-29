using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json.Serialization;
using LibreHardwareMonitor.Hardware;

namespace PCUCHardwareProbe.Services;

/// <param name="Slot">CCD 内的物理位置；出厂屏蔽的核心会跳号。</param>
public sealed record CoreOffsetSlot(
    [property: JsonPropertyName("ccd")] uint Ccd,
    [property: JsonPropertyName("slot")] uint Slot,
    [property: JsonPropertyName("offset")] int Offset
);

/// <summary>
/// 读取当前生效的逐核心 Curve Optimizer 偏移，只读不写。
/// SMU 模块本身不限制命令，因此这里只允许发送固定的读取命令，不提供任何可传入命令编号的入口。
/// </summary>
public static class RyzenCoreOffsetReader
{
    private const ulong GetCoreOffsetCommand = 0xD5;
    /// <summary>RyzenSMU 模块中 Granite Ridge（Ryzen 9000 桌面版）的编号；其他型号的命令编号可能不同，一律不读。</summary>
    private const ulong GraniteRidgeCodeName = 17;
    private const uint CcdCount = 2;
    private const uint SlotsPerCcd = 8;
    private const string PawnIoLibrary = "PawnIOLib";
    private const string SmuModuleResource = "LibreHardwareMonitor.Resources.PawnIo.RyzenSMU.bin";
    private const string PciMutexName = @"Global\Access_PCI";
    private static readonly TimeSpan PciMutexTimeout = TimeSpan.FromSeconds(3);

    static RyzenCoreOffsetReader()
    {
        NativeLibrary.SetDllImportResolver(typeof(RyzenCoreOffsetReader).Assembly, ResolvePawnIo);
    }

    public static IReadOnlyList<CoreOffsetSlot> Read()
    {
        Marshal.ThrowExceptionForHR(pawnio_open(out var handle));
        try
        {
            var module = LoadSmuModule();
            Marshal.ThrowExceptionForHR(pawnio_load(handle, module, (nuint)module.Length));

            var codeName = new ulong[1];
            Marshal.ThrowExceptionForHR(Execute(handle, "ioctl_get_code_name", [], codeName));
            if (codeName[0] != GraniteRidgeCodeName)
            {
                throw new NotSupportedException("core offsets can only be read on Ryzen 9000 desktop processors");
            }

            using var pciMutex = new Mutex(false, PciMutexName);
            return ReadSlots(coreMask => ReadOffset(handle, pciMutex, coreMask));
        }
        finally
        {
            _ = pawnio_close(handle);
        }
    }

    /// <summary>逐个读取物理位置；读取函数返回空表示该位置没有可用核心。</summary>
    public static IReadOnlyList<CoreOffsetSlot> ReadSlots(Func<uint, int?> readOffset)
    {
        var slots = new List<CoreOffsetSlot>();
        for (uint ccd = 0; ccd < CcdCount; ccd++)
        {
            for (uint slot = 0; slot < SlotsPerCcd; slot++)
            {
                if (readOffset((ccd << 28) | (slot << 20)) is { } offset)
                {
                    slots.Add(new CoreOffsetSlot(ccd, slot, offset));
                }
            }
        }

        return slots;
    }

    private static int? ReadOffset(nint handle, Mutex pciMutex, uint coreMask)
    {
        AcquirePciMutex(pciMutex);
        try
        {
            var output = new ulong[6];
            var result = Execute(
                handle, "ioctl_send_smu_command", [GetCoreOffsetCommand, coreMask, 0, 0, 0, 0, 0], output);
            return result == 0 ? unchecked((int)(uint)output[0]) : null;
        }
        finally
        {
            pciMutex.ReleaseMutex();
        }
    }

    private static void AcquirePciMutex(Mutex pciMutex)
    {
        try
        {
            if (!pciMutex.WaitOne(PciMutexTimeout))
            {
                throw new TimeoutException("another monitoring app is using the hardware interface");
            }
        }
        catch (AbandonedMutexException)
        {
            // 上一个持有者异常退出时，锁已转交给当前线程。
        }
    }

    private static byte[] LoadSmuModule()
    {
        using var stream = typeof(Computer).Assembly.GetManifestResourceStream(SmuModuleResource)
            ?? throw new FileNotFoundException("the RyzenSMU module is missing");
        using var buffer = new MemoryStream();
        stream.CopyTo(buffer);
        return buffer.ToArray();
    }

    private static nint ResolvePawnIo(string libraryName, Assembly assembly, DllImportSearchPath? searchPath)
    {
        // 探针以管理员权限运行，只从 Program Files 加载。
        return libraryName == PawnIoLibrary
            ? NativeLibrary.Load(Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "PawnIO", "PawnIOLib.dll"))
            : 0;
    }

    private static int Execute(nint handle, string name, ulong[] input, ulong[] output) =>
        pawnio_execute(handle, name, input, (nuint)input.Length, output, (nuint)output.Length, out _);

    [DllImport(PawnIoLibrary)]
    private static extern int pawnio_open(out nint handle);

    [DllImport(PawnIoLibrary)]
    private static extern int pawnio_load(nint handle, byte[] blob, nuint size);

    [DllImport(PawnIoLibrary, CharSet = CharSet.Ansi)]
    private static extern int pawnio_execute(
        nint handle, string name, ulong[] input, nuint inputCount, [Out] ulong[] output, nuint outputCount, out nuint returned);

    [DllImport(PawnIoLibrary)]
    private static extern int pawnio_close(nint handle);
}
