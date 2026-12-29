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

    internal sealed record Frame(int Width, int Height, int[] Pixels)
    {
        // A few Shell DIBs mix straight-alpha borders with premultiplied
        // artwork. Only repair pixels impossible in Pbgra32.
        internal void NormalizeAlpha()
        {
            // Legacy Shell frames use translucent gray and near-transparent
            // white on all four edges. Preserve real outlines and white logos.
            bool ShellEdge(int i)=>Pixels[i]==0x33a0a0a0;
            bool framed=Width==Height && Width>=32 && Enumerable.Range(3,Width-6).All(i=>
                ShellEdge(i) && ShellEdge(Pixels.Length-1-i) && ShellEdge(i*Width) && ShellEdge((i+1)*Width-1));
            for (int i=0;i<Pixels.Length;i++)
            {
                int p=Pixels[i], a=p>>>24;
                if (a==255 || p==0) continue;
                if (framed && a<=64 && (i<2*Width || i>=Pixels.Length-2*Width || i%Width<2 || i%Width>=Width-2))
                {
                    Pixels[i]=0;
                    continue;
                }
                int r=(p>>16)&255, g=(p>>8)&255, b=p&255;
                if (r<=a && g<=a && b<=a) continue;
                int Scale(int channel)=>(channel*a+127)/255;
                Pixels[i]=(a<<24)|(Scale(r)<<16)|(Scale(g)<<8)|Scale(b);
            }
        }

        // Count translucent detail inside the icon, but ignore the shell's
        // faint outer frame. A thin glyph can still span the full canvas.
        internal int InkSpan()
        {
            int margin=Width/16;
            int left=Width, right=-1, top=Height, bottom=-1;
            bool solid=false;
            for (int y=0; y<Height; y++)
                for (int x=0; x<Width; x++)
                {
                    int alpha=Pixels[y*Width+x] >>> 24;
                    if (alpha>=128) solid=true;
                    else if (alpha<64 || x<margin || x>=Width-margin || y<margin || y>=Height-margin) continue;
                    left=Math.Min(left,x);
                    right=Math.Max(right,x);
                    top=Math.Min(top,y);
                    bottom=y;
                }
            return solid ? Math.Max(right-left,bottom-top)+1 : 0;
        }
    }

    // The shell can center a small native icon in a much larger bitmap.
    // Ask for a matching size instead of cropping artwork or scaling a border.
    internal static Frame SelectFrame(Frame original, Func<int,Frame?> read)
    {
        if (original.Width<=16 || original.Width!=original.Height) return original;
        int span=original.InkSpan();
        double fill=(double)span/original.Width;
        if (span==0 || fill>.70) return original;
        int size=span switch { <=16=>16, <=24=>24, <=32=>32, <=48=>48, <=64=>64, <=96=>96, _=>128 };
        if (size>=original.Width) return original;
        // An intentionally padded icon usually has the same proportions at
        // every size. Only switch when the smaller frame clearly improves them.
        var candidate=read(size);
        if (candidate==null || candidate.Width!=candidate.Height || candidate.Width>=original.Width) return original;
        double next=(double)candidate.InkSpan()/candidate.Width;
        return next>=.70 && next-fill>=.18 ? candidate : original;
    }

    internal static BitmapSource? Load(string path,int size=256,int minimumSourceSize=1)
    {
        IImageFactory? factory = null;
        try
        {
            Guid iid = typeof(IImageFactory).GUID;
            if (SHCreateItemFromParsingName(path,0,ref iid,out factory) != 0) return null;
            var original=Read(factory,size);
            if (original==null || original.Width<minimumSourceSize) return null;
            var best=SelectFrame(original,requested=>Read(factory,requested));
            best.NormalizeAlpha();
            var image=BitmapSource.Create(best.Width,best.Height,96,96,PixelFormats.Pbgra32,null,best.Pixels,best.Width*4);
            image.Freeze();
            return image;
        }
        catch (Exception ex) when (ex is COMException or ArgumentException or NotSupportedException) { return null; }
        finally { if (factory != null) Marshal.ReleaseComObject(factory); }
    }

    // Copy the icon DIB before releasing its handle, including on a failed retry.
    private static Frame? Read(IImageFactory factory,int size)
    {
        nint handle = 0;
        try
        {
            if (factory.GetImage(new() { Width=size, Height=size },size==256 ? 5u : 4u,out handle) != 0 || handle == 0 ||
                GetBitmap(handle,Marshal.SizeOf<Bitmap>(),out var b) == 0 ||
                b.Pixels == 0 || b.Bits != 32 || b.Width is <1 or >1024 || b.Height is <1 or >1024 ||
                b.Stride != b.Width*4) return null;
            var pixels = new int[b.Width*b.Height];
            for (int y=0; y<b.Height; y++)
                Marshal.Copy(b.Pixels+(b.Height-y-1)*b.Stride,pixels,y*b.Width,b.Width);
            return pixels.Any(p=>(p>>24)!=0) ? new Frame(b.Width,b.Height,pixels) : null;
        }
        catch (Exception ex) when (ex is COMException or ArgumentException or NotSupportedException) { return null; }
        finally
        {
            if (handle != 0) DeleteObject(handle);
        }
    }
}
