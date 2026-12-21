using System.Runtime.InteropServices;

namespace IDock;

// Explorer can replace the taskbar's clipping region on a show request.
// Alpha remains effective while a cross-thread hide request is in flight.
// Both the main process and guard capture the pre-takeover style.
internal sealed class TaskbarOpacity : IDisposable
{
    private const int ExStyle=-20, Layered=0x80000;
    private const uint Alpha=2;
    [DllImport("user32",EntryPoint="GetWindowLongW",SetLastError=true)]
    private static extern int Style(nint hwnd,int index);
    [DllImport("user32",EntryPoint="SetWindowLongW",SetLastError=true)]
    private static extern int SetStyle(nint hwnd,int index,int value);
    [DllImport("user32")] private static extern bool GetLayeredWindowAttributes(nint hwnd,out uint key,out byte opacity,out uint flags);
    [DllImport("user32")] private static extern bool SetLayeredWindowAttributes(nint hwnd,uint key,byte opacity,uint flags);

    private readonly record struct Original(Tray Bar,bool Layered,uint Key,byte Opacity,uint Flags);
    private readonly ExplorerTrays windows;
    private readonly List<Original> saved=[];
    private bool disposed;

    internal TaskbarOpacity(ExplorerTrays windows,Tray[] bars)
    {
        this.windows=windows;
        foreach (var bar in bars)
        {
            if (!windows.Exists(bar)) continue;
            int style=Style(bar.Handle,ExStyle);
            if (style==0 && Marshal.GetLastWin32Error()!=0) continue;
            if ((style&Layered)==0) saved.Add(new(bar,false,0,255,0));
            else if (GetLayeredWindowAttributes(bar.Handle,out uint key,out byte opacity,out uint flags))
                saved.Add(new(bar,true,key,opacity,flags));
        }
    }

    internal static bool Transparent(Tray bar) =>
        GetLayeredWindowAttributes(bar.Handle,out _,out byte opacity,out uint flags) &&
        (flags&Alpha)!=0 && opacity==0;

    internal void Maintain()
    {
        if (disposed) return;
        foreach (var state in saved)
        {
            var bar=state.Bar;
            if (Transparent(bar) || !windows.Exists(bar)) continue;
            var h=bar.Handle;
            int style=Style(h,ExStyle);
            if (style==0 && Marshal.GetLastWin32Error()!=0) continue;
            bool add=(style&Layered)==0;
            if (add && SetStyle(h,ExStyle,style|Layered)==0 && Marshal.GetLastWin32Error()!=0) continue;
            if (SetLayeredWindowAttributes(h,0,0,Alpha) && Transparent(bar)) continue;
            if (add && windows.Exists(bar)) RemoveLayer(h);
            Timing.Mark("taskbar-alpha-unavailable",h);
        }
    }

    private static void RemoveLayer(nint hwnd)
    {
        int style=Style(hwnd,ExStyle);
        if ((style&Layered)!=0) SetStyle(hwnd,ExStyle,style&~Layered);
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed=true;
        foreach (var state in saved)
        {
            var bar=state.Bar;
            if (!windows.Exists(bar) || !Transparent(bar)) continue;
            var h=bar.Handle;
            if (state.Layered)
                SetLayeredWindowAttributes(h,state.Key,state.Opacity,state.Flags);
            else
            {
                // Remove only the bit we added, preserving current placement,
                // topmost status and any unrelated changes by Explorer.
                RemoveLayer(h);
                if (Transparent(bar)) SetLayeredWindowAttributes(h,0,255,Alpha);
            }
        }
        saved.Clear();
    }
}
