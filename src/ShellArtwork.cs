using System.Runtime.InteropServices;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace IDock;

internal static class ShellArtwork
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Size { public int Width, Height; }
    [StructLayout(LayoutKind.Sequential)]
    private struct Bitmap
    {
        public int Type, Width, Height, Stride;
        public ushort Planes, Bits;
        public nint Pixels;
    }
    [ComImport, Guid("BCC18B79-BA16-442F-80C4-8A59C30C463B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IImageFactory
    {
        [PreserveSig] int GetImage(Size requested, uint flags, out nint bitmap);
    }
    [DllImport("shell32",CharSet=CharSet.Unicode,ExactSpelling=true)]
    private static extern int SHCreateItemFromParsingName(string path,nint context,ref Guid iid,out IImageFactory factory);
    [DllImport("gdi32",EntryPoint="GetObjectW")]
    private static extern int GetBitmap(nint bitmap,int size,out Bitmap info);
    [DllImport("gdi32")] private static extern bool DeleteObject(nint handle);

    // Request the large icon, never a document thumbnail. Copy the DIB's alpha
    // channel explicitly and share the frozen source between monitor windows.
    internal static BitmapSource? Load(string path,int size=256)
    {
        IImageFactory? factory = null;
        nint handle = 0;
        try
        {
            Guid iid = typeof(IImageFactory).GUID;
            if (SHCreateItemFromParsingName(path,0,ref iid,out factory) != 0 ||
                factory.GetImage(new() { Width=size, Height=size },size==256 ? 5u : 4u,out handle) != 0 || handle == 0 ||
                GetBitmap(handle,Marshal.SizeOf<Bitmap>(),out var b) == 0 ||
                b.Pixels == 0 || b.Bits != 32 || b.Width is <1 or >1024 || b.Height is <1 or >1024 ||
                b.Stride != b.Width*4) return null;
            var pixels = new int[b.Width*b.Height];
            for (int y=0; y<b.Height; y++)
                Marshal.Copy(b.Pixels+(b.Height-y-1)*b.Stride,pixels,y*b.Width,b.Width);
            if (!pixels.Any(p=>(p>>24)!=0)) return null;
            var image = BitmapSource.Create(b.Width,b.Height,96,96,PixelFormats.Pbgra32,null,pixels,b.Stride);
            image.Freeze();
            return image;
        }
        catch (Exception ex) when (ex is COMException or ArgumentException or NotSupportedException) { return null; }
        finally
        {
            if (handle != 0) DeleteObject(handle);
            if (factory != null) Marshal.ReleaseComObject(factory);
        }
    }
}
