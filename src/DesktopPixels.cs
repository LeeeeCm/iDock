using System.Runtime.InteropServices;

namespace IDock;

internal sealed class DesktopPixels : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Info
    {
        public int Size,Width,Height;
        public ushort Planes,Bits;
        public int Compression,ImageSize,X,Y,Used,Important;
    }
    internal const uint ExcludeFromCapture = 0x11;
    [DllImport("user32")] internal static extern bool SetWindowDisplayAffinity(nint window, uint affinity);
    [DllImport("user32")] internal static extern bool GetWindowDisplayAffinity(nint window, out uint affinity);
    [DllImport("user32")] private static extern nint GetDC(nint hwnd);
    [DllImport("user32")] private static extern int ReleaseDC(nint hwnd,nint dc);
    [DllImport("gdi32")] private static extern nint CreateCompatibleDC(nint dc);
    [DllImport("gdi32")] private static extern nint CreateDIBSection(nint dc,ref Info info,uint usage,out nint output,nint section,uint offset);
    [DllImport("gdi32")] private static extern nint SelectObject(nint dc,nint obj);
    [DllImport("gdi32")] private static extern bool DeleteObject(nint obj);
    [DllImport("gdi32")] private static extern bool DeleteDC(nint dc);
    [DllImport("gdi32")] private static extern bool GdiFlush();
    [DllImport("gdi32")] private static extern bool BitBlt(nint dc,int x,int y,int width,int height,nint from,int sx,int sy,uint mode);
    private nint dest,bitmap,bits,original;
    private int width,height;
    internal delegate void Consume(ReadOnlySpan<int> pixels);
    public bool Read(PixelRect rect, int[] pixels)
    {
        if (pixels.Length != (long)rect.Width*rect.Height) return false;
        return Read(rect, data=>data.CopyTo(pixels));
    }

    // The DIB belongs exclusively to the sampler thread. Expose it only
    // synchronously after GdiFlush, before reuse or disposal on that thread.
    internal unsafe bool Read(PixelRect rect, Consume consume)
    {
        if (rect.Width<=0 || rect.Height<=0 || (long)rect.Width*rect.Height>int.MaxValue/4) return false;
        nint screen = GetDC(0);
        if (screen == 0) return false;
        try
        {
            if (width != rect.Width || height != rect.Height || bits == 0)
            {
                Dispose();
                width = rect.Width;
                height = rect.Height;
                var info = new Info { Size = Marshal.SizeOf<Info>(), Width=width, Height=-height, Planes=1, Bits=32 };
                dest = CreateCompatibleDC(screen);
                bitmap = CreateDIBSection(screen,ref info,0,out bits,0,0);
                if (dest == 0 || bitmap == 0 || bits == 0) { Dispose(); return false; }
                original = SelectObject(dest,bitmap);
                if (original == 0 || original == -1) { Dispose(); return false; }
            }
            if (!BitBlt(dest,0,0,width,height,screen,rect.Left,rect.Top,0x00CC0020) || !GdiFlush()) return false;
        }
        finally { ReleaseDC(0,screen); }
        consume(new ReadOnlySpan<int>((void*)bits,width*height));
        return true;
    }
    public void Dispose()
    {
        if (original != 0 && original != -1) SelectObject(dest,original);
        if (bitmap != 0) DeleteObject(bitmap);
        if (dest != 0) DeleteDC(dest);
        dest = bitmap = bits = original = 0;
    }
}
