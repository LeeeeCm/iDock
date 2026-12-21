using System.Runtime.CompilerServices;

namespace IDock;

internal readonly record struct GlassInsets(int Left,int Top,int Right,int Bottom);
internal readonly record struct GlassRegion(PixelRect Box,bool Side,int Radius,int Blur,double Strength,
    Finish Material,double Scale=1,GlassInsets Insets=default)
{
    internal PixelRect Capture => new(Box.Left-Insets.Left,Box.Top-Insets.Top,
        Box.Right+Insets.Right,Box.Bottom+Insets.Bottom);
}

// All sampling and lighting is performed on the glass worker, never on the UI thread.
internal sealed class LiveLens
{
    private GlassRegion area;
    private readonly int w,h;
    private readonly int stride,origin;
    // The four corners share a profile. Straight runs reuse its last row/column.
    // Dx and Dy use 1/256 pixel coordinates for continuous slider movement.
    private readonly record struct Ray(ushort Dx,ushort Dy,byte OutsideX,byte OutsideY,byte Reflection,byte Shine);
    private Ray[]? profile;
    private int extent;
    public readonly int[] Pixels;
    public double Luminance { get; private set; }

    internal LiveLens(GlassRegion region,bool externalOutput=false)
    {
        area=region;
        w=area.Box.Width;
        h=area.Box.Height;
        stride=area.Capture.Width;
        origin=area.Insets.Top*stride+area.Insets.Left;
        Pixels=externalOutput ? [] : new int[w*h];
        SetOptics(area.Radius,area.Strength);
    }

    internal void SetStrength(double strength) => SetOptics(area.Radius,strength);

    internal void SetOptics(int radius,double strength)
    {
        area=area with { Radius=radius, Strength=Math.Clamp(strength,0,100) };
        if (area.Material!=Finish.Liquid) return;
        double k=area.Strength/100, scale=area.Scale;
        double half=Math.Min(w,h)*.5;
        double r=Math.Clamp(area.Radius,0,half);
        // A corner edit changes the rays, never the full-size output. Keep
        // the table at its high-water size for the lifetime of this lens.
        int required=(int)Math.Ceiling(Math.Min(half,Math.Max(r,Math.Min(80,44*scale))));
        if (profile==null || required>extent)
        {
            extent=required;
            profile=new Ray[(extent+1)*(extent+1)];
        }
        if (area.Strength==0) return;
        // A square menu edge still has an optical bevel. Higher settings
        // increase both penetration and travel while leaving text centres calm.
        double width=Math.Min(half,Math.Min(80,Math.Min(44*scale,22*scale+r*.82)))*(.54+.46*k);
        double travel=Math.Min(half*1.14,width*(1.08+.46*k))*k;
        double shine=Math.Min(width,scale*(3+6*k));
        double Bend(double distance)
        {
            double slope=Math.Max(0,1-distance/width);
            return travel*slope*(.36+.64*slope);
        }
        for(int y=0;y<=extent;y++)
        for(int x=0;x<=extent;x++)
        {
            double a=r-x-.5,b=r-y-.5;
            double u=Math.Max(0,a),v=Math.Max(0,b);
            double norm=Math.Sqrt(u*u+v*v);
            double depth=Math.Max(0,r-norm-Math.Min(0,Math.Max(a,b)));
            int index=y*(extent+1)+x;
            if (depth>=width) { profile[index]=default; continue; }
            double nx=norm>0 ? u/norm : a>b ? 1 : 0;
            double ny=norm>0 ? v/norm : b>=a ? 1 : 0;
            if (2*x+1>=w) nx=0;
            if (2*y+1>=h) ny=0;
            // A nearest-edge normal flips abruptly across the corner bisector.
            // Ease between the radial rim and the independent planar faces.
            double blend=r>0 ? Math.Min(1,norm/r) : 0;
            blend*=blend*(3-2*blend);
            double bend=Bend(depth);
            double dx=nx*bend*blend+Bend(x+.5)*(1-blend);
            double dy=ny*bend*blend+Bend(y+.5)*(1-blend);
            double fresnel=Math.Max(0,1-depth/shine);
            double outside=depth+scale*5;
            double corner=Math.Max(0,1-Math.Max(x,y)/Math.Min(half,width*1.4));
            double sparkle=corner*fresnel*fresnel*fresnel;
            profile[index]=new(
                (ushort)Math.Round(Math.Min(w-1-x,dx)*256),
                (ushort)Math.Round(Math.Min(h-1-y,dy)*256),
                (byte)Math.Round(nx*outside),(byte)Math.Round(ny*outside),
                (byte)Math.Round(150*k*fresnel*fresnel),(byte)Math.Round(152*k*sparkle));
        }
    }

    private static long Pack(int p) => (long)(p&255) | ((long)(p>>8&255)<<20) | ((long)(p>>16&255)<<40);
    private static void Pass(ReadOnlySpan<int> src,Span<int> dst,int length,int count,int radius,int start,int pitch)
    {
        int span=radius*2+1;
        // With sums <= 93*255 the rounding error is smaller than 1/span.
        // This gives the same integer average without three divisions per pixel.
        long reciprocal=((1L<<32)+span-1)/span;
        for(int row=0;row<count;row++)
        {
            int offset=start+row*pitch;
            long sum=Pack(src[offset])*(radius+1);
            for(int i=1;i<=radius;i++) sum+=Pack(src[offset+Math.Min(i,length-1)]);
            for(int col=0;col<length;col++)
            {
                dst[col*count+row]=(int)(((sum&0xfffff)*reciprocal)>>32) |
                    (int)((((sum>>20)&0xfffff)*reciprocal)>>32)<<8 |
                    (int)(((sum>>40)*reciprocal)>>32)<<16;
                sum+=Pack(src[offset+Math.Min(length-1,col+radius+1)])-Pack(src[offset+Math.Max(0,col-radius)]);
            }
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int Mix(int a,int b,int t)
    {
        const int rb=0xff00ff;
        return unchecked(((((a&rb)*(256-t)+(b&rb)*t)>>8)&rb) |
            ((((a&0xff00)*(256-t)+(b&0xff00)*t)>>8)&0xff00));
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int Sample(ReadOnlySpan<int> image,int p,int dx,int dy,int fx,int fy)
    {
        int c=image[p];
        if (fx!=0) c=Mix(c,image[p+dx],fx);
        if (fy==0) return c;
        int d=image[p+dy];
        return Mix(c,fx==0 ? d : Mix(d,image[p+dy+dx],fx),fy);
    }

    // Meter a short outward ray in the same capture. Its hue and luminance
    // follow nearby windows even when only the outside of the glass changes.
    private int Reflect(ReadOnlySpan<int> frame,int x,int y,int ox,int oy,int color,int weight,int shine)
    {
        x+=area.Insets.Left;
        y+=area.Insets.Top;
        int ex=Math.Clamp(x+ox,0,stride-1);
        int ey=Math.Clamp(y+oy,0,h+area.Insets.Top+area.Insets.Bottom-1);
        int mid=frame[(y+(ey-y)/2)*stride+x+(ex-x)/2];
        int far=frame[ey*stride+ex];
        int near=frame[y*stride+x];
        int env=Mix(Mix(near,far,128),mid,128);
        int level=((env>>16)*54+(env>>8&255)*183+(env&255)*19)>>8;
        int light=Math.Min(192,((level-100)*weight+shine*(104+level))>>8);
        var reflected=Mix(color,env,weight);
        return Mix(reflected,light<0 ? 0 : 0xffffff,Math.Abs(light));
    }

    private void Refract(ReadOnlySpan<int> frame,ReadOnlySpan<int> blurred,Span<int> pixels)
    {
        int cols=(w+1)/2,rows=(h+1)/2;
        int step=area.Side ? -h : 1;
        for(int y=0;y<rows;y++)
        {
            int left=area.Side ? (w-1)*h+y : y*w;
            int right=area.Side ? y : y*w+w-1;
            int below=area.Side ? h-1-2*y : (h-1-2*y)*w;
            int row=Math.Min(y,extent)*(extent+1);
            for(int x=0;x<cols;x++,left+=step,right-=step)
            {
                var ray=profile![row+Math.Min(x,extent)];
                int sx=x+(ray.Dx>>8), sy=y+(ray.Dy>>8);
                int top=sy*w,bottom=(h-1-sy)*w;
                int opposite=w-1-sx;
                int fx=ray.Dx&255,fy=ray.Dy&255;
                int tl=Sample(blurred,top+sx,1,w,fx,fy);
                int tr=Sample(blurred,top+opposite,-1,w,fx,fy);
                int bl=Sample(blurred,bottom+sx,1,-w,fx,fy);
                int br=Sample(blurred,bottom+opposite,-1,-w,fx,fy);
                if (ray.Reflection!=0)
                {
                    int ox=ray.OutsideX,oy=ray.OutsideY,t=ray.Reflection;
                    tl=Reflect(frame,x,y,-ox,-oy,tl,t,ray.Shine);
                    tr=Reflect(frame,w-1-x,y,ox,-oy,tr,t,0);
                    bl=Reflect(frame,x,h-1-y,-ox,oy,bl,t,0);
                    br=Reflect(frame,w-1-x,h-1-y,ox,oy,br,t,ray.Shine);
                }
                pixels[left]=tl|Alpha;
                pixels[right]=tr|Alpha;
                pixels[left+below]=bl|Alpha;
                pixels[right+below]=br|Alpha;
            }
        }
    }

    private const int Alpha=unchecked((int)0xff000000);
    public void Render(ReadOnlySpan<int> frame,int[]? scratch=null) =>
        Render(frame,scratch??new int[Pixels.Length],Pixels);

    internal void Render(ReadOnlySpan<int> frame,Span<int> blurred,Span<int> pixels)
    {
        if (pixels.Length!=w*h || blurred.Length<w*h)
            throw new ArgumentException("Mismatched lens storage");
        int radius=Math.Clamp(area.Blur,1,46);
        Pass(frame,pixels,w,h,radius,origin,stride);
        Pass(pixels,blurred,h,w,radius,0,h);
        Pass(blurred,pixels,w,h,radius,0,w);
        Pass(pixels,blurred,h,w,radius,0,h);
        if (profile!=null && area.Strength>0) Refract(frame,blurred,pixels);
        else if (!area.Side)
            for(int i=0;i<pixels.Length;i++) pixels[i]=blurred[i]|Alpha;
        else
            for(int x=0;x<w;x++)
            for(int y=0;y<h;y++) pixels[(w-1-x)*h+y]=blurred[y*w+x]|Alpha;
        long light=0;
        for(int i=0;i<pixels.Length;i+=32)
        {
            int color=pixels[i]&0xffffff;
            light+=(color>>16)*54+(color>>8&255)*183+(color&255)*19;
        }
        Luminance=light/(256d*((pixels.Length+31)/32));
    }
}
