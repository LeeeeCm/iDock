using System.Runtime.InteropServices;
using System.Windows.Threading;

namespace IDock;

// Only remember the two Windows keys and whether another key joined the gesture.
internal struct StartGesture
{
    private int held;
    private bool solo;

    public bool Step(int key, bool up, bool modified=false)
    {
        int bit=key switch { 0x5b=>1, 0x5c=>2, _=>0 };
        if (bit==0) { solo=false; return false; }
        if (!up)
        {
            if ((held & bit)==0) solo=held==0 && !modified;
            held|=bit;
            return false;
        }
        bool tap=solo && held==bit && !modified;
        held&=~bit;
        solo=false;
        return tap;
    }
}

internal sealed class StartKey : IDisposable
{
    private delegate nint Callback(int code,nint message,nint data);
    [DllImport("user32")] private static extern nint SetWindowsHookExW(int type,Callback callback,nint module,uint thread);
    [DllImport("user32")] private static extern bool UnhookWindowsHookEx(nint handle);
    [DllImport("user32")] private static extern nint CallNextHookEx(nint handle,int code,nint message,nint data);
    [DllImport("kernel32")] private static extern nint GetModuleHandleW(nint name);
    [DllImport("user32")] private static extern short GetAsyncKeyState(int key);

    private readonly Dispatcher ui=Dispatcher.CurrentDispatcher;
    private readonly Action toggle, unavailable;
    private readonly Callback callback;
    private volatile Dispatcher? pump;
    private volatile bool stopped;
    private StartGesture gesture;
    private SwitchGesture switchGesture;
    private readonly Action<SwitchCommand>? switchWindow;
    internal volatile SwitchBindings Bindings;

    // Immutable snapshot from the UI thread. Leave solo Win to Windows
    // wherever the pointer would target a disabled Dock.
    internal volatile PixelRect[] PassThrough = [];
    internal static bool OverFullscreen(PixelRect[] areas, EdgeBehavior.CursorPoint p)
    {
        foreach (var b in areas)
            if (p.X >= b.Left && p.X < b.Right && p.Y >= b.Top && p.Y < b.Bottom) return true;
        return false;
    }

    private bool PassThroughWin()
    {
        var areas = PassThrough;
        return areas.Length != 0 && EdgeBehavior.GetCursorPos(out var p) && OverFullscreen(areas, p);
    }

    public StartKey(Action toggle, Action unavailable,Action<SwitchCommand>? switchWindow=null)
    {
        this.switchWindow=switchWindow;
        this.toggle=toggle;
        this.unavailable=unavailable;
        callback=Filter;
        // A slow layout or icon load on the UI thread must never stall typing.
        new Thread(Listen) { IsBackground=true, Name="iDock Start" }.Start();
    }

    private void Listen()
    {
        pump=Dispatcher.CurrentDispatcher;
        if (stopped) return;
        var hook=SetWindowsHookExW(13,callback,GetModuleHandleW(0),0); // WH_KEYBOARD_LL
        if (hook==0)
        {
            ui.BeginInvoke(() => { if (!stopped) unavailable(); });
            return;
        }
        try { if (!stopped) Dispatcher.Run(); }
        finally { UnhookWindowsHookEx(hook); }
    }

    private nint Filter(int code,nint message,nint data)
    {
        if (code==0 && !stopped)
        {
            int key=Marshal.ReadInt32(data);
            bool up=message is 0x101 or 0x105;
            bool tab=key==9;
            bool navigation=tab || key is 13 or 27 or >=37 and <=40;
            bool win=navigation && (GetAsyncKeyState(0x5b)<0 || GetAsyncKeyState(0x5c)<0);
            bool alt=(Marshal.ReadInt32(data,8)&0x20)!=0; // LLKHF_ALTDOWN
            bool intercepted=switchGesture.Step(key,up,alt,win,tab && GetAsyncKeyState(0x10)<0,
                navigation && GetAsyncKeyState(0x11)<0,Bindings,out var command);
            bool modified=key is 0x5b or 0x5c &&
                (GetAsyncKeyState(0x10)<0 || GetAsyncKeyState(0x11)<0 || GetAsyncKeyState(0x12)<0);
            bool start=gesture.Step(key,up,modified);
            if (command!=SwitchCommand.None)
            {
                if (tab && (alt || win)) ShellCommands.MaskModifier();
                ui.BeginInvoke(DispatcherPriority.Input,()=>{if (!stopped) switchWindow?.Invoke(command);});
            }
            if (intercepted) return 1;
            if (start && !PassThroughWin() && ShellCommands.ReleaseStartKey((ushort)key))
            {
                ui.BeginInvoke(DispatcherPriority.Input,() => { if (!stopped) toggle(); });
                return 1;
            }
        }
        return CallNextHookEx(0,code,message,data);
    }

    public void Dispose()
    {
        stopped=true;
        pump?.BeginInvokeShutdown(DispatcherPriority.Send);
    }
}
