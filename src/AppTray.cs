using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;

namespace IDock;

// Register iDock like any other Windows app. The executable contains all
// sizes of the same mark used by the Home button and the shortcuts.
internal sealed class AppTray : IDisposable
{
    private const uint IconId=0x1d0c;
    private const int Callback=0x8000+0x5d0;
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    private struct IconData
    {
        public int Size;
        public nint Owner;
        public uint Id,Flags,Message;
        public nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=128)] public string Tip;
        public uint State,Mask;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string Info;
        public uint Version;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=64)] public string Title;
        public uint InfoFlags;
        public Guid Guid;
        public nint Balloon;
    }
    [DllImport("shell32",CharSet=CharSet.Unicode)] private static extern bool Shell_NotifyIcon(uint op,ref IconData icon);
    [DllImport("shell32",CharSet=CharSet.Unicode)] private static extern uint ExtractIconEx(string path,int index,out nint large,nint small,uint count);
    [DllImport("user32")] private static extern bool DestroyIcon(nint icon);

    private readonly HwndSource source;
    private readonly DesktopHost host;
    private readonly uint created;
    private IconData icon;
    private ContextMenu? menu;
    private bool disposed;

    internal AppTray(DesktopHost host,DockWindow dock,uint created)
    {
        this.host=host;
        this.created=created;
        source=(HwndSource)PresentationSource.FromVisual(dock);
        if (Environment.ProcessPath is not { } exe || ExtractIconEx(exe,0,out var image,0,1)!=1 || image==0) return;
        icon=new IconData { Owner=source.Handle, Id=IconId, Flags=7, Message=Callback, Icon=image,
            Size=Marshal.SizeOf<IconData>(), Tip="iDock",Info="",Title="" };
        source.AddHook(Receive);
        Register();
    }

    private void Register()
    {
        if (!Shell_NotifyIcon(0,ref icon)) Shell_NotifyIcon(1,ref icon);
    }

    private nint Receive(nint hwnd,int msg,nint w,nint l,ref bool handled)
    {
        if (disposed) return 0;
        if (msg==created && created!=0) Register();
        if (msg!=Callback || w!=IconId) return 0;
        handled=true;
        if (l is 0x202 or 0x205) source.Dispatcher.BeginInvoke(()=>
        {
            if (disposed) return;
            var dock=host.PointerDock();
            if (l==0x202)
            {
                if (!dock.Settings.IsVisible) dock.OpenSettings();
                return;
            }
            if (menu!=null) menu.IsOpen=false;
            menu=dock.ThemedMenu(dock,PlacementMode.MousePoint);
            DockWindow.MenuAction(menu,"iDock 控制中心",dock.OpenSettings);
            DockWindow.MenuAction(menu,host.Replacing ? "恢复 Windows 任务栏" : "替换 Windows 任务栏",host.ToggleReplacement);
            menu.Items.Add(new Separator());
            DockWindow.MenuAction(menu,"退出 iDock",host.Exit);
            menu.IsOpen=true;
        });
        return 0;
    }

    public void Dispose()
    {
        if (disposed || icon.Icon==0) return;
        disposed=true;
        if (menu!=null) menu.IsOpen=false;
        if (!source.IsDisposed) source.RemoveHook(Receive);
        Shell_NotifyIcon(2,ref icon);
        DestroyIcon(icon.Icon);
    }
}
