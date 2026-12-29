using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace IDock;

// Notification area of the replacement taskbar. This window has no surface.
// The native shell continues to maintain its own state for immediate recovery.
internal sealed partial class TrayService : IDisposable
{
    private const string ClassName="Shell_TrayWnd";
    private const uint CopyData=0x4a;
    private delegate nint Procedure(nint hwnd,uint message,nint w,nint l);
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    private struct WindowClass
    {
        internal uint Style;
        internal Procedure Proc;
        internal int Extra,WindowExtra;
        internal nint Instance,Icon,Cursor,Background,Menu;
        internal string Name;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct Packet { internal nint Type; internal uint Length; internal nint Data; }
    [DllImport("kernel32",CharSet=CharSet.Unicode)] private static extern nint GetModuleHandle(string? name);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern ushort RegisterClass(ref WindowClass wc);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern bool UnregisterClass(string name,nint module);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint CreateWindowEx(uint ex,string name,string title,uint style,
        int x,int y,int width,int height,nint parent,nint menu,nint instance,nint data);
    [DllImport("user32")] private static extern bool DestroyWindow(nint h);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint FindWindow(string name,string? title);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint DefWindowProc(nint h,uint msg,nint w,nint l);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint SendMessageTimeout(nint h,uint msg,nint w,nint l,uint flags,uint timeout,out nint result);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern bool SendNotifyMessage(nint h,uint msg,nint w,nint l);
    [DllImport("user32")] private static extern nint CopyIcon(nint icon);
    [DllImport("user32")] private static extern bool DestroyIcon(nint icon);

    private readonly Tray shell;
    private readonly ExplorerTrays explorer=new();
    private readonly Dispatcher ui=Dispatcher.CurrentDispatcher;
    private readonly Thread worker;
    private readonly uint created;
    private volatile Dispatcher? pump;
    private volatile bool stopped;
    private nint handle;
    private readonly object gate=new();
    private readonly Dictionary<string,Item> items=[];
    private int queued;
    internal event Action? Changed;
    internal static Action<int,int,int,bool,bool>? RegistrationTrace;

    internal TrayService(Tray primary,uint taskbarCreated)
    {
        shell=primary;
        created=taskbarCreated;
        worker=new Thread(Run) { IsBackground=true,Name="iDock notification area" };
        worker.SetApartmentState(ApartmentState.STA);
        worker.Start();
    }

    internal bool ShellIntact => explorer.Exists(shell);
    internal bool IsReceiver
    {
        get
        {
            var current=Volatile.Read(ref handle);
            return !stopped && current!=0 && FindWindow(ClassName,null)==current;
        }
    }
    private void Run()
    {
        var wc=new WindowClass { Instance=GetModuleHandle(null),Name=ClassName,Proc=Receive };
        // Explorer may briefly reshow the primary bar during appbar negotiation.
        // Wait on the notification worker while the guard finishes hiding it.
        for (int i=0;i<80 && !stopped && ShellIntact && explorer.Shown(shell);i++) Thread.Sleep(20);
        if (stopped || !ShellIntact || explorer.Shown(shell) || FindWindow(ClassName,null)!=shell.Handle ||
            RegisterClass(ref wc)==0) return;
        try
        {
            pump=Dispatcher.CurrentDispatcher;
            handle=CreateWindowEx(0x08000088,ClassName,"iDock",0x80000000,0,0,0,0,0,0,wc.Instance,0);
            if (handle==0 || FindWindow(ClassName,null)!=handle || stopped) return;
            // Do not block the WPF dispatcher on applications re-adding icons.
            if (created!=0) SendNotifyMessage(0xffff,created,0,0);
            var check=new DispatcherTimer { Interval=TimeSpan.FromSeconds(1) };
            check.Tick+=(_,_)=>Maintain();
            check.Start();
            Dispatcher.Run();
            check.Stop();
        }
        finally
        {
            if (handle!=0) DestroyWindow(handle);
            UnregisterClass(ClassName,wc.Instance);
            GC.KeepAlive(wc.Proc);
            lock(gate) items.Clear();
            Notify();
        }
    }

    private void Maintain()
    {
        if (stopped || !ShellIntact)
        {
            pump?.BeginInvokeShutdown(DispatcherPriority.Send);
            return;
        }
        if (FindWindow(ClassName,null)==shell.Handle) Display.SetWindowPos(handle,-1,0,0,0,0,0x213);
        lock(gate)
        {
            foreach (var (key,item) in items.ToArray())
                if (!item.Target.Alive) { items.Remove(key); Notify(); }
        }
    }

    private nint Receive(nint h,uint msg,nint w,nint l)
    {
        if (msg!=CopyData || l==0) return DefWindowProc(h,msg,w,l);
        var packet=Marshal.PtrToStructure<Packet>(l);
        if (packet.Data==0 || packet.Length is 0 or >65536 || !ShellIntact) return 0;
        // Forward only tray / appbar data to the verified original shell.
        if (packet.Type is not (0 or 1 or 3)) return 0;
        bool accepted=false;
        bool needsAdd=false;
        try
        {
            if (packet.Type==3 && !stopped && ContextRect(w,packet,out var position)) return position;
            if (packet.Type==1 && !stopped) accepted=ReceiveIcon(w,packet,out needsAdd);
        }
        catch (Exception e) when (e is ArgumentException or InvalidOperationException or COMException
            or System.ComponentModel.Win32Exception or NotSupportedException or System.IO.IOException) { }
        SendMessageTimeout(shell.Handle,msg,w,l,0x22,350,out nint result);
        // Explorer can still know the icon from before takeover. A successful
        // mirror update is not an initial registration with this taskbar.
        if (needsAdd) return 0;
        return accepted && result==0 ? 1 : result;
    }

    private static BitmapSource? Snapshot(nint icon)
    {
        nint copy=icon==0 ? 0 : CopyIcon(icon);
        if (copy==0) return null;
        try
        {
            var source=Imaging.CreateBitmapSourceFromHIcon(copy,Int32Rect.Empty,BitmapSizeOptions.FromEmptyOptions());
            if (source.PixelWidth>512 || source.PixelHeight>512) return null;
            source.Freeze();
            return source;
        }
        finally { DestroyIcon(copy); }
    }

    private int generation;
    private bool ReceiveIcon(nint sender,Packet packet,out bool needsAdd)
    {
        needsAdd=false;
        // The shell wire layout uses 32-bit handles on both x64 and x86.
        // Read only fixed notification fields, never balloon text or paths.
        nint data=packet.Data;
        int Get(int offset)=>Marshal.ReadInt32(data,offset);
        if (packet.Length<964 || Get(0)!=0x34753423 || Get(8)!=956) return false;
        int op=Get(4),flags=Get(20);
        nint owner=Get(12);
        if (RegistrationTrace!=null && WindowTarget.GetWindowThreadProcessId(owner,out int traced)!=0)
            RegistrationTrace(traced,op,flags,sender==owner,Get(24)>=0x400 && Get(24)<=0xffff);
        if (owner==0 || sender!=owner || op is <0 or >4 or 3) return false;
        uint tid=WindowTarget.GetWindowThreadProcessId(owner,out int pid);
        if (tid==0) return false;
        uint id=(uint)Get(16);
        Guid guid=(flags&32)!=0 ? Marshal.PtrToStructure<Guid>(data+944) : Guid.Empty;
        string key=guid==Guid.Empty ? $"{owner}:{id}" : guid.ToString("N");
        lock(gate)
        {
            items.TryGetValue(key,out var old);
            if (old!=null && (old.Target.Owner!=owner || old.Target.Pid!=pid || old.Target.Thread!=tid))
            {
                if (old.Target.Alive) return false;
                old=null;
            }
            if (op==2)
            {
                if (items.Remove(key)) Notify();
                return old!=null;
            }
            if (op==4)
            {
                if (old==null || Get(808) is not (0 or 3 or 4)) return false;
                items[key]=old with { Target=old.Target with { Version=Get(808) } };
                Notify();
                return true;
            }
            if (old==null && items.Count>=1024) return false;
            if (op==1 && old==null && (flags&7)==0) return false;
            var image=(flags&2)!=0 ? Snapshot(Get(28)) : old?.Image;
            var name=(flags&4)!=0 ? Marshal.PtrToStringUni(data+32,128).Split('\0')[0].Trim() : old?.Name ?? "";
            if (name.Length==0 && old==null) name=TraySnapshot.InitialName(pid,id,guid);
            bool hidden=(flags&8)!=0 && (Get(292)&1)!=0 ? (Get(288)&1)!=0 : old?.Hidden??false;
            uint callback=(flags&1)!=0 ? (uint)Get(24) : old?.Target.Callback??0;
            var target=new Target(owner,pid,tid,id,callback,op==0 ? 0 : old?.Target.Version??0);
            needsAdd=op==1 && old==null && !target.Callable;
            var item=new Item(old?.Key??"live-"+(++generation),name,
                old?.Initial is { Length:>0 } initial ? initial : name,image,hidden,target);
            items[key]=item;
            Notify();
            return target.Callable;
        }
    }

    private void Notify()
    {
        if (stopped || Changed==null || Interlocked.Exchange(ref queued,1)!=0 || ui.HasShutdownStarted) return;
        ui.BeginInvoke(DispatcherPriority.Background,()=>
        {
            Interlocked.Exchange(ref queued,0);
            if (!stopped) Changed?.Invoke();
        });
    }

    public void Dispose()
    {
        stopped=true;
        pump?.BeginInvokeShutdown(DispatcherPriority.Send);
        worker.Join(750);
    }
}
