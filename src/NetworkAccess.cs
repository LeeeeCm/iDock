using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Xml.Linq;

namespace IDock;

internal sealed record WirelessNetwork(Guid Adapter, string Hex, string Name, string Profile, int Signal,
    bool Connected, bool Secured, int Auth, int Cipher, bool Available)
{
    public bool NeedsPassword => Secured && Profile.Length == 0;
    public bool Supported => Available && (Profile.Length > 0 || (Auth == 7 && Cipher == 4) || (!Secured && Auth == 1));
    public string Detail => Connected ? "已连接" : !Available ? "当前不可用" : Profile.Length > 0 ? "已保存" :
        !Supported ? "需要系统配置" : Secured ? "WPA2 个人级" : "开放网络";
}

// Only read advertised network names and profile names. A new network uses a
// temporary profile. No saved key is queried, logged or written to disk.
internal sealed class NetworkAccess : IDisposable
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct AdapterInfo
    {
        public Guid Id;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Description;
        public uint State;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct AvailableNetwork
    {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Profile;
        public uint Length;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)] public byte[] Ssid;
        public int Type, Bssids, Connectable, Reason, Count;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 8)] public int[] Phys;
        public int More, Signal, Secured, Auth, Cipher, Flags, Reserved;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct Connection
    {
        public int Mode;
        [MarshalAs(UnmanagedType.LPWStr)] public string Profile;
        public nint Ssid, Bssid;
        public int Type, Flags;
    }

    [DllImport("wlanapi")] private static extern int WlanOpenHandle(uint version, nint reserved, out uint negotiated, out nint handle);
    [DllImport("wlanapi")] private static extern int WlanCloseHandle(nint handle, nint reserved);
    [DllImport("wlanapi")] private static extern int WlanEnumInterfaces(nint handle, nint reserved, out nint interfaces);
    [DllImport("wlanapi")] private static extern int WlanGetAvailableNetworkList(nint handle, ref Guid id, uint flags, nint reserved, out nint items);
    [DllImport("wlanapi")] private static extern int WlanConnect(nint handle, ref Guid id, ref Connection connection, nint reserved);
    [DllImport("wlanapi")] private static extern int WlanDisconnect(nint handle, ref Guid id, nint reserved);
    [DllImport("wlanapi")] private static extern int WlanScan(nint handle, ref Guid id, nint ssid, nint ie, nint reserved);
    [DllImport("wlanapi")] private static extern void WlanFreeMemory(nint memory);
    private readonly nint client;
    public NetworkAccess() => Check(WlanOpenHandle(2, 0, out _, out client));
    private static void Check(int code) { if (code != 0) throw new Win32Exception(code); }
    public void Dispose() => WlanCloseHandle(client, 0);

    private static IEnumerable<T> Read<T>(nint list) where T : struct
    {
        try
        {
            int count = Marshal.ReadInt32(list);
            int size = Marshal.SizeOf<T>();
            for (int i = 0; i < count; i++) yield return Marshal.PtrToStructure<T>(list + 8 + i * size);
        }
        finally { WlanFreeMemory(list); }
    }

    public WirelessNetwork[] List(bool refresh = false)
    {
        Check(WlanEnumInterfaces(client, 0, out var interfaces));
        var adapters = Read<AdapterInfo>(interfaces).ToArray();
        if (adapters.Length == 0) throw new Win32Exception(1168);
        var list = new List<WirelessNetwork>();
        foreach (var adapter in adapters)
        {
            var id = adapter.Id;
            if (refresh)
            {
                Check(WlanScan(client, ref id, 0, 0, 0));
                Thread.Sleep(1200);
            }
            Check(WlanGetAvailableNetworkList(client, ref id, 0, 0, out var available));
            foreach (var n in Read<AvailableNetwork>(available))
            {
                if (n.Type != 1 || n.Length is 0 or > 32) continue;
                string hex = Convert.ToHexString(n.Ssid, 0, (int)n.Length);
                string name = Encoding.UTF8.GetString(n.Ssid, 0, (int)n.Length).Replace('\r',' ').Replace('\n',' ');
                list.Add(new(id, hex, name, n.Profile, n.Signal, (n.Flags & 1) != 0, n.Secured != 0,
                    n.Auth, n.Cipher, n.Connectable != 0));
            }
        }
        return list.OrderByDescending(n => n.Connected).ThenByDescending(n => n.Profile.Length > 0)
            .ThenByDescending(n => n.Signal).DistinctBy(n => (n.Adapter,n.Hex,n.Auth,n.Cipher)).ToArray();
    }

    internal static string Temporary(WirelessNetwork n, string password)
    {
        if (!n.Supported || n.Profile.Length > 0) throw new ArgumentException();
        if (n.Secured && (password.Length is < 8 or > 63 || password.Any(c => c < 32 || c > 126))) throw new ArgumentException();
        XNamespace ns = "http://www.microsoft.com/networking/WLAN/profile/v1";
        XElement Part(string name, params object[] values) => new(ns + name, values);
        var security = Part("security", Part("authEncryption", Part("authentication", n.Secured ? "WPA2PSK" : "open"),
            Part("encryption", n.Secured ? "AES" : "none"), Part("useOneX", false)));
        if (n.Secured) security.Add(Part("sharedKey", Part("keyType", "passPhrase"), Part("protected", false), Part("keyMaterial", password)));
        return Part("WLANProfile", Part("name", "iDock-" + n.Hex), Part("SSIDConfig", Part("SSID", Part("hex", n.Hex))),
            Part("connectionType","ESS"), Part("connectionMode","manual"), Part("MSM", security)).ToString(SaveOptions.DisableFormatting);
    }

    public async Task<bool> Change(WirelessNetwork n, string password, CancellationToken token)
    {
        var id = n.Adapter;
        var found = List().FirstOrDefault(a => a.Adapter == id && a.Hex == n.Hex && a.Auth == n.Auth && a.Cipher == n.Cipher &&
            a.Profile == n.Profile && a.Connected == n.Connected);
        if (found == null) return false;
        token.ThrowIfCancellationRequested();
        if (n.Connected) Check(WlanDisconnect(client, ref id, 0));
        else
        {
            if (!found.Supported) return false;
            var connection = new Connection { Mode = n.Profile.Length == 0 ? 1 : 0, Type = 1,
                Profile = n.Profile.Length == 0 ? Temporary(n, password) : n.Profile };
            Check(WlanConnect(client, ref id, ref connection, 0));
        }
        for (int i = 0; i < 26; i++)
        {
            await Task.Delay(500, token).ConfigureAwait(false);
            if (List().Any(a => a.Adapter == id && a.Hex == n.Hex && a.Connected) != n.Connected) return true;
        }
        return false;
    }
}
