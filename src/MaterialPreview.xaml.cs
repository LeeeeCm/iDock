using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Effects;

namespace IDock;

public partial class MaterialPreview : UserControl
{
    // Use one reproducible backdrop for all four real GlassPanel pairs.
    // No additional capture channel, no rendering while settings are closed.
    private static readonly SolidColorBrush BackdropColor = GlassPanel.Brush("#73767C");
    private Finish material;
    private int radius=-1, strength=-1;
    private bool initialized;
    private bool highContrast;
    private double roundness, refraction;
    private LiveLens? bodyLens,dotLens;
    // Previews on the same dispatcher are painted serially on a solid backdrop.
    [ThreadStatic] private static int[]? solid;
    [ThreadStatic] private static int[]? scratch;

    public MaterialPreview()
    {
        Resources["GlassScene"]=new GlassPanel.Scene(0,false,null);
        IsVisibleChanged+=(_,_)=>{ if (IsVisible) Refresh(); else bodyLens=dotLens=null; };
    }

    // A quick reopen can use the same miniature. Drop it along with
    // the separate settings surface after the reversal interval.
    internal void ReleasePreview()
    {
        if (!initialized || IsVisible) return;
        Body.DropFrame();
        Dot.DropFrame();
    }

    internal void Configure(Finish finish,double round,double lens)
    {
        if (material!=finish) { radius=-1; bodyLens=dotLens=null; }
        material=finish;
        roundness=round;
        refraction=lens;
        if (IsVisible) Refresh();
    }

    private void Refresh()
    {
        if (!initialized)
        {
            InitializeComponent();
            Resources["GlassScene"]=new GlassPanel.Scene(0,false,null);
            initialized=true;
            Backdrop.Fill=BackdropColor;
            if (material==Finish.Clear)
                Mini.Effect=new DropShadowEffect { BlurRadius=5, ShadowDepth=2, Opacity=.55 };
            else
                Body.ShadowRadius=Dot.ShadowRadius=12;
        }
        int nextRadius=(int)Math.Round(35*roundness/100);
        int nextStrength=material==Finish.Liquid ? (int)Math.Round(refraction) : 0;
        if (radius==nextRadius && strength==nextStrength && highContrast==SystemParameters.HighContrast &&
            (material is Finish.Black or Finish.Clear || Body.HasFrame && Dot.HasFrame)) return;
        highContrast=SystemParameters.HighContrast;
        radius=nextRadius;
        strength=nextStrength;
        Draw(Body,ref bodyLens);
        Draw(Dot,ref dotLens);
    }

    private void Draw(GlassPanel sheet,ref LiveLens? lens)
    {
        sheet.CornerRadius=new(radius);
        sheet.Apply(material);
        if (material is not (Finish.Liquid or Finish.Frost) || SystemParameters.HighContrast) return;
        int w=(int)sheet.Width,h=(int)sheet.Height;
        if (solid==null || solid.Length<w*h)
        {
            solid=new int[w*h];
            scratch=new int[w*h];
            var color=BackdropColor.Color;
            Array.Fill(solid,color.R<<16 | color.G<<8 | color.B);
        }
        var region=new GlassRegion(new(0,0,w,h),false,radius,material==Finish.Frost?19:4,strength,material);
        if (lens==null) lens=new LiveLens(region);
        else lens.SetOptics(radius,strength);
        lens.Render(solid,scratch);
        sheet.PresentFrame(region,lens);
    }

}
