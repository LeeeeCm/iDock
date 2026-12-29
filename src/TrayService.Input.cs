using System.Runtime.InteropServices;
using System.Windows.Media.Imaging;

namespace IDock;

internal sealed partial class TrayService
{
    [DllImport("user32")] private static extern bool PostMessage(nint h,uint message,nint w,nint l);
    [DllImport("user32")] private static extern bool AllowSetForegroundWindow(int processId);

    internal sealed record Item(string Key,string Name,string Initial,BitmapSource? Image,bool Hidden,Target Target);
    private sealed record ContextIcon(Item Item,PixelRect Rect,long Until);
    private ContextIcon? contextIcon;

    internal void PrepareContext(Item? item,PixelRect rect)
    {
        lock(gate)
            contextIcon=item==null ? null : new(item,rect,Environment.TickCount64+1800);
    }

    // Shell_NotifyIconGetRect asks the taskbar for two packed pairs, size
    // followed by origin. Answer only for the verified icon being opened.
    private bool ContextRect(nint sender,Packet packet,out nint result)
    {
        result=0;
        if (packet.Length!=40 || Marshal.ReadInt32(packet.Data)!=0x34753423 ||
            Marshal.ReadInt32(packet.Data,8)!=32) return false;
        int part=Marshal.ReadInt32(packet.Data,4);
        if (part is not (1 or 2)) return false;
        nint owner=Marshal.ReadInt32(packet.Data,16);
        uint id=(uint)Marshal.ReadInt32(packet.Data,20);
        var guid=Marshal.PtrToStructure<Guid>(packet.Data+24);
        if (owner!=sender) return false;
        string key=guid==Guid.Empty ? $"{owner}:{id}" : guid.ToString("N");
        lock(gate)
        {
            if (contextIcon is not { } active || Environment.TickCount64>=active.Until ||
                !items.TryGetValue(key,out var current) || current.Hidden || current.Key!=active.Item.Key ||
                current.Target!=active.Item.Target || !current.Target.Alive) return false;
            var r=active.Rect;
            if (r.Left is <short.MinValue or >short.MaxValue || r.Top is <short.MinValue or >short.MaxValue)
                return false;
            result=part==1 ? (ushort)r.Left | (r.Top<<16) : (ushort)r.Width | (r.Height<<16);
            return true;
        }
    }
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
