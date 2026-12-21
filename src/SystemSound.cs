using System.Runtime.InteropServices;

namespace IDock;

internal static class SystemSound
{
    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface Enumerator
    {
        void EnumEndpoints();
        void GetDefaultAudioEndpoint(int flow, int role, out Device device);
    }
    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface Device
    {
        void Activate(ref Guid service, int context, nint parameters, [MarshalAs(UnmanagedType.IUnknown)] out object result);
    }
    [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface Volume
    {
        void Register();
        void Unregister();
        void ChannelCount();
        void SetDecibels();
        void SetScalar(float value, nint context);
        void GetDecibels();
        void GetScalar(out float value);
        void SetChannel();
        void SetChannelScalar();
        void GetChannel();
        void GetChannelScalar();
        void SetMute([MarshalAs(UnmanagedType.Bool)] bool value, nint context);
        void GetMute([MarshalAs(UnmanagedType.Bool)] out bool value);
    }

    public static (int Level, bool Muted)? Access(int? level = null, bool? mute = null)
    {
        Enumerator? devices = null;
        Device? speaker = null;
        object? endpoint = null;
        try
        {
            var cls = Type.GetTypeFromCLSID(new Guid("BCDE0395-E52F-467C-8E3D-C4579291692E"), true)!;
            devices = (Enumerator)Activator.CreateInstance(cls)!;
            devices.GetDefaultAudioEndpoint(0, 1, out speaker);
            Guid iid = typeof(Volume).GUID;
            speaker.Activate(ref iid, 23, 0, out endpoint);
            var volume = (Volume)endpoint;
            if (mute.HasValue) volume.SetMute(mute.Value, 0);
            if (level.HasValue) volume.SetScalar(Math.Clamp(level.Value, 0, 100) / 100f, 0);
            volume.GetScalar(out float actual);
            volume.GetMute(out bool muted);
            return ((int)Math.Round(actual * 100), muted);
        }
        catch (Exception ex) when (ex is COMException or InvalidCastException or UnauthorizedAccessException) { return null; }
        finally
        {
            if (endpoint != null) Marshal.ReleaseComObject(endpoint);
            if (speaker != null) Marshal.ReleaseComObject(speaker);
            if (devices != null) Marshal.ReleaseComObject(devices);
        }
    }
}
