using IDock;
using Frame = IDock.ShellArtwork.Frame;

internal static class ShellArtworkChecks
{
    private static Frame Glyph(int size, int width, int height, int alpha=255, bool border=false)
    {
        var pixels=new int[size*size];
        int left=(size-width)/2, top=(size-height)/2;
        for (int y=0; y<size; y++)
            for (int x=0; x<size; x++)
                if (x>=left && x<left+width && y>=top && y<top+height)
                    pixels[y*size+x]=alpha<<24;
                else if (border && (x==1 || x==size-2 || y==1 || y==size-2))
                    pixels[y*size+x]=0x60606060;
        return new Frame(size,size,pixels);
    }

    internal static void Run()
    {
        var framed=Glyph(64,32,32);
        for(int i=0;i<64;i++)
            framed.Pixels[i]=framed.Pixels[4095-i]=framed.Pixels[i*64]=framed.Pixels[i*64+63]=0x33a0a0a0;
        framed.NormalizeAlpha();
        if (framed.Pixels[32]!=0 || framed.InkSpan()!=32) throw new Exception("Shell border retained");
        var mixed=new Frame(2,2,[0x07ffffff,0x33a0a0a0,0x60505050,unchecked((int)0xffffffff)]);
        mixed.NormalizeAlpha();
        if (!mixed.Pixels.SequenceEqual(new[]{0x07070707,0x33202020,0x60505050,-1}))
            throw new Exception("Shell alpha repair changed valid artwork or retained a white fringe");
        foreach (var (canvas,ink,native) in new[] { (256,43,48), (64,43,48), (256,29,32), (128,15,16), (48,22,24), (256,91,96) })
        {
            var large=Glyph(canvas,ink,ink,border:true);
            var small=Glyph(native,ink,ink);
            int reads=0;
            var selected=ShellArtwork.SelectFrame(large,size=>{ reads++; return size==native ? small : null; });
            if (selected!=small || reads!=1) throw new Exception($"Wrong native icon size for {ink}/{canvas}");
        }
        Console.WriteLine("PASS native frames replace padded large and menu icons with one retry");
        var outlined=Glyph(256,47,24,96,border:true);
        outlined.Pixels[128*256+106]=unchecked((int)0xffffffff);
        var nativeOutline=Glyph(48,47,24,96);
        nativeOutline.Pixels[24*48+2]=unchecked((int)0xffffffff);
        if (ShellArtwork.SelectFrame(outlined,size=>size==48 ? nativeOutline : null)!=nativeOutline)
            throw new Exception("Faint interior detail was lost along with the shell border");
        Console.WriteLine("PASS translucent interior detail contributes to native size");
        foreach (var original in new[] { Glyph(256,232,232), Glyph(256,5,241), Glyph(256,239,6),
                                         Glyph(256,120,120,96), Glyph(64,0,0), Glyph(16,9,9) })
        {
            if (ShellArtwork.SelectFrame(original,_=>throw new Exception("Unnecessary shell query"))!=original)
                throw new Exception("Changed normal, thin or translucent artwork");
        }
        Console.WriteLine("PASS full, thin, translucent and empty icons skip retries");
        var padded=Glyph(256,84,84);
        foreach (var other in new Frame?[] { null, padded, Glyph(96,32,32), Glyph(96,52,56), Glyph(96,90,90,80) })
            if (ShellArtwork.SelectFrame(padded,_=>other)!=padded)
                throw new Exception("Lost original artwork after inconclusive retry");
        Console.WriteLine("PASS missing or similarly padded alternatives preserve the original");
    }
}
