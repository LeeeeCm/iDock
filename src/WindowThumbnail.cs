using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace IDock;

// Keep only compositor handles for visible tiles. No screen captures or disk cache.
internal sealed class WindowThumbnail : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Properties
    {
        public uint Flags;
        public PixelRect Destination, Source;
        public byte Opacity;
        public int Visible, ClientOnly;
    }
    [DllImport("dwmapi")] private static extern int DwmRegisterThumbnail(nint destination,nint source,out nint handle);
    [DllImport("dwmapi")] private static extern int DwmUnregisterThumbnail(nint handle);
    [DllImport("dwmapi")] private static extern int DwmQueryThumbnailSourceSize(nint handle,out EdgeBehavior.CursorPoint size);
    [DllImport("dwmapi")] private static extern int DwmUpdateThumbnailProperties(nint handle,ref Properties properties);
    private nint handle;
    internal static int LiveCount { get; private set; }

    internal static WindowThumbnail? Attach(Window owner,FrameworkElement tile,WindowRef source)
    {
        nint hwnd=new WindowInteropHelper(owner).Handle;
        if (hwnd==0 || !NativeWindows.SameWindow(source,NativeWindows.WindowIdentity(source.Handle)) ||
            DwmRegisterThumbnail(hwnd,source.Handle,out var registration)!=0) return null;
        var result=new WindowThumbnail { handle=registration };
        LiveCount++;
        if (DwmQueryThumbnailSourceSize(registration,out var size)==0 && size.X>0 && size.Y>0)
        {
            var a=tile.TranslatePoint(new(),owner);
            var dpi=System.Windows.Media.VisualTreeHelper.GetDpi(owner);
            var width=tile.ActualWidth*dpi.DpiScaleX;
            var height=tile.ActualHeight*dpi.DpiScaleY;
            double scale=Math.Min(width/size.X,height/size.Y);
            int w=(int)(size.X*scale), h=(int)(size.Y*scale);
            int left=(int)Math.Round(a.X*dpi.DpiScaleX+(width-w)/2);
            int top=(int)Math.Round(a.Y*dpi.DpiScaleY+(height-h)/2);
            var properties=new Properties { Flags=1|4|8, Destination=new(left,top,left+w,top+h), Opacity=255, Visible=1 };
            if (w>0 && h>0 && DwmUpdateThumbnailProperties(registration,ref properties)==0) return result;
        }
        result.Dispose();
        return null;
    }

    public void Dispose()
    {
        if (handle==0) return;
        DwmUnregisterThumbnail(handle);
        handle=0;
        LiveCount--;
    }
}
