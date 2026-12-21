using System.Runtime.InteropServices;
using System.Windows.Media.Imaging;

namespace IDock;

internal sealed partial class TrayService
{
    [DllImport("user32")] private static extern bool PostMessage(nint h,uint message,nint w,nint l);
    [DllImport("user32")] private static extern bool AllowSetForegroundWindow(int processId);

    internal sealed record Item(string Key,string Name,string Initial,BitmapSource? Image,bool Hidden,Target Target);
    internal readonly record struct Target(nint Owner,int Pid,uint Thread,uint Id,uint Callback,int Version)
    {
        internal bool Alive => WindowTarget.GetWindowThreadProcessId(Owner,out int pid)==Thread && pid==Pid;
        internal bool Callable => Callback is >=0x400 and <=0xffff;
        internal (nint W,nint L) Encode(int code,int x,int y) => Version==4
            ? ((ushort)x | (y<<16),(int)(Id<<16) | (ushort)code)
            : ((nint)Id,code);
    }

    internal Item[] Snapshot()
    {
        lock(gate) return stopped ? [] : items.Values.Where(i=>!i.Hidden && i.Target.Alive &&
            (i.Target.Callable || i.Image!=null && i.Name.Length!=0)).ToArray();
    }

    internal bool Send(Item item,int code,int x,int y)
    {
        var target=item.Target;
        if (stopped || !target.Callable || !target.Alive) return false;
        lock(gate)
        {
            if (!items.Values.Any(i=>i.Key==item.Key && i.Target==target && !i.Hidden)) return false;
        }
        bool SendOne(int command)
        {
            var (w,l)=target.Encode(command,x,y);
            return PostMessage(target.Owner,target.Callback,w,l);
        }
        // A tray owner normally calls SetForegroundWindow before TrackPopupMenu.
        // Permit just the validated recipient of this user-initiated right click.
        if (code==0x204 && target.Pid>0) AllowSetForegroundWindow(target.Pid);
        if (!SendOne(code)) return false;
        if (target.Version>=3)
        {
            if (code==0x202) return SendOne(0x400); // NIN_SELECT
            if (code==0x205) return SendOne(0x7b); // WM_CONTEXTMENU
        }
        return true;
    }
}
