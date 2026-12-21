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
    private EdgeBehavior.CursorPoint size;
    private readonly Window owner;
    private readonly FrameworkElement tile;
    private WindowThumbnail(Window owner,FrameworkElement tile,nint handle)
    {
        this.owner=owner;
        this.tile=tile;
        this.handle=handle;
    }
    internal static int LiveCount { get; private set; }

    internal static WindowThumbnail? Attach(Window owner,FrameworkElement tile,WindowRef source,double opacity)
    {
        nint hwnd=new WindowInteropHelper(owner).Handle;
        if (hwnd==0 || !NativeWindows.SameWindow(source,NativeWindows.WindowIdentity(source.Handle)) ||
            DwmRegisterThumbnail(hwnd,source.Handle,out var registration)!=0) return null;
        var result=new WindowThumbnail(owner,tile,registration);
        LiveCount++;
        if (DwmQueryThumbnailSourceSize(registration,out result.size)==0 && result.size.X>0 &&
            result.size.Y>0 && result.Update(opacity)) return result;
        result.Dispose();
        return null;
    }

    // DWM composites separately from the WPF visual tree. Match the actual
    // animated slot rather than leaving a stationary, opaque image above it.
    internal bool Update(double opacity)
    {
        var bounds=tile.TransformToAncestor(owner).TransformBounds(new Rect(tile.RenderSize));
        var dpi=System.Windows.Media.VisualTreeHelper.GetDpi(owner);
        double width=bounds.Width*dpi.DpiScaleX,height=bounds.Height*dpi.DpiScaleY;
        double scale=Math.Min(width/size.X,height/size.Y);
        int w=(int)(size.X*scale), h=(int)(size.Y*scale);
        int left=(int)Math.Round(bounds.X*dpi.DpiScaleX+(width-w)/2);
        int top=(int)Math.Round(bounds.Y*dpi.DpiScaleY+(height-h)/2);
        var properties=new Properties { Flags=1|4|8, Destination=new(left,top,left+w,top+h),
            Opacity=(byte)Math.Round(255*opacity), Visible=1 };
        return w>0 && h>0 && DwmUpdateThumbnailProperties(handle,ref properties)==0;
    }

    public void Dispose()
    {
        if (handle==0) return;
        DwmUnregisterThumbnail(handle);
        handle=0;
        LiveCount--;
    }
}
