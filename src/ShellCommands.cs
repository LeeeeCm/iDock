using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;

namespace IDock;

internal enum ShellKey { Start, Desktop, TaskView, Search }

internal static class ShellCommands
{
    [StructLayout(LayoutKind.Sequential)]
    private struct KeyboardInput
    {
        public ushort Key, Scan;
        public uint Flags, Time;
        public nuint Extra;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Input
    {
        public uint Type;
        public KeyboardInput Key;
        // The native INPUT union is sized for MOUSEINPUT.
        private uint padding1, padding2;
    }

    [DllImport("user32")] private static extern uint SendInput(uint count, Input[] input, int size);
    [DllImport("user32")] private static extern short GetAsyncKeyState(int key);
    internal static (ushort Modifier, ushort Key) Chord(ShellKey key) => key switch
    {
        ShellKey.Start => (0x11, 0x1B), // Ctrl+Esc
        ShellKey.Desktop => (0x5B, 0x44),
        ShellKey.TaskView => (0x5B, 0x09),
        ShellKey.Search => (0x5B, 0x53),
        _ => throw new ArgumentOutOfRangeException(nameof(key))
    };

    private static Input Press(ushort key, uint flags) => new()
    {
        Type = 1, Key = new() { Key = key, Flags = flags | (key is 0x5B or 0x5C ? 1u : 0u) }
    };

    // A captured Tab is invisible to Explorer. Mark the modifier as part
    // of a chord so its real release doesn't also open Start or a menu.
    internal static void MaskModifier()
    {
        Input[] keys=[Press(0xE8,0),Press(0xE8,2)];
        if (SendInput(2,keys,Marshal.SizeOf<Input>())==1) SendInput(1,[keys[1]],Marshal.SizeOf<Input>());
    }

    // Leave Win-down and every chord untouched. Only for a completed solo tap,
    // precede the matching release with an unassigned key so Explorer doesn't
    // also open Start. If injection is blocked, let the original release through.
    internal static bool ReleaseStartKey(ushort key)
    {
        Input[] keys = [Press(0xE8,0), Press(0xE8,2), Press(key,2)];
        uint sent=SendInput(3,keys,Marshal.SizeOf<Input>());
        if (sent==1) SendInput(1,[keys[1]],Marshal.SizeOf<Input>());
        return sent==3;
    }

    public static bool Invoke(ShellKey action)
    {
        if (new[] { 0x10, 0x11, 0x12, 0x5B, 0x5C }.Any(k => GetAsyncKeyState(k) < 0)) return false;
        var (mod, key) = Chord(action);
        Input[] keys = [Press(mod, 0), Press(key, 0), Press(key, 2), Press(mod, 2)];
        var count = SendInput(4, keys, Marshal.SizeOf<Input>());
        if (count is > 0 and < 4) SendInput(2, [keys[2], keys[3]], Marshal.SizeOf<Input>());
        return count == 4;
    }

    public static bool Open(string path)
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
            return true;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException or IOException
                                        or UnauthorizedAccessException or ArgumentException) { return false; }
    }
}
