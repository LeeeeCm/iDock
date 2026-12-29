using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace IDock;

// Bound only to realized rows. A recycled container must never receive the
// previous item's icon when Shell extraction completes asynchronously.
public sealed class MenuArtwork : Grid
{
    internal static string SettingsPath => System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),
        "ImmersiveControlPanel","SystemSettings.exe");
    private static readonly SemaphoreSlim workers = new(2);
    private static readonly Dictionary<string,ImageSource> cache = new(StringComparer.OrdinalIgnoreCase);
    private readonly Image icon = new() { Stretch=Stretch.Uniform };
    private readonly Border stencil=new() { Visibility=Visibility.Collapsed };
    private readonly TextBlock fallback = new() { FontFamily=new FontFamily("Segoe MDL2 Assets"),
        TextAlignment=TextAlignment.Center,VerticalAlignment=VerticalAlignment.Center,FontSize=15 };
    private CancellationTokenSource? pending;
    public static readonly DependencyProperty PathProperty=DependencyProperty.Register(nameof(Path),typeof(string),
        typeof(MenuArtwork),new PropertyMetadata(null,(d,_)=>((MenuArtwork)d).Load()));
    public static readonly DependencyProperty SymbolProperty=DependencyProperty.Register(nameof(Symbol),typeof(string),
        typeof(MenuArtwork),new PropertyMetadata("\uECAA",(d,e)=>((MenuArtwork)d).fallback.Text=(string)e.NewValue));
    public string? Path { get=>(string?)GetValue(PathProperty); set=>SetValue(PathProperty,value); }
    public string Symbol { get=>(string)GetValue(SymbolProperty); set=>SetValue(SymbolProperty,value); }
    internal ImageSource? Source => icon.Source;
    static MenuArtwork()
    {
        WidthProperty.OverrideMetadata(typeof(MenuArtwork),new FrameworkPropertyMetadata(22d));
        HeightProperty.OverrideMetadata(typeof(MenuArtwork),new FrameworkPropertyMetadata(22d));
    }
    public MenuArtwork()
    {
        IsHitTestVisible=false;
        RenderOptions.SetBitmapScalingMode(icon,BitmapScalingMode.HighQuality);
        fallback.Text=Symbol;
        Children.Add(fallback);
        Children.Add(icon);
        stencil.SetResourceReference(BackgroundProperty,"Ink");
        Children.Add(stencil);
        Loaded+=(_,_)=>{ fallback.FontSize=Math.Max(15,Width*.7); Load(); };
        Unloaded+=(_,_)=>{ pending?.Cancel(); SetImage(null); };
    }
    private void SetImage(ImageSource? image)
    {
        icon.Source=image;
        bool tint=image is System.Windows.Media.Imaging.BitmapSource bitmap && BarPanel.IsStencil(bitmap,.65);
        stencil.OpacityMask=tint ? new ImageBrush(image) { Stretch=Stretch.Uniform } : null;
        stencil.Visibility=tint ? Visibility.Visible : Visibility.Collapsed;
        icon.Visibility=tint ? Visibility.Collapsed : Visibility.Visible;
        fallback.Visibility=image==null ? Visibility.Visible : Visibility.Collapsed;
    }
    private async void Load()
    {
        pending?.Cancel();
        var path=Path;
        SetImage(null);
        if (!IsLoaded || string.IsNullOrEmpty(path)) return;
        if (cache.TryGetValue(path,out var saved)) { SetImage(saved); return; }
        using var request=pending=new CancellationTokenSource();
        var token=request.Token;
        try
        {
            await workers.WaitAsync(token);
            ImageSource? result;
            try
            {
                result=await Task.Run(()=>
                {
                    if (RegisteredApps.IsEntry(path)) return ShellArtwork.Load(path,64);
                    if (!ProgramsCatalog.Local(path)) return null;
                    if (path.EndsWith(".lnk",StringComparison.OrdinalIgnoreCase) && ProgramsCatalog.Read(path)==null)
                        return RegisteredApps.LinkArtwork(path) is string app ? ShellArtwork.Load(app,64) : null;
                    return (ImageSource?)ShellArtwork.Load(path,64) ?? NativeWindows.IconFor(path);
                },token);
            }
            finally { workers.Release(); }
            if (result==null || token.IsCancellationRequested) return;
            await Dispatcher.InvokeAsync(()=>
            {
                if (!IsLoaded || token.IsCancellationRequested || Path!=path) return;
                if (cache.Count>=96) cache.Remove(cache.Keys.First());
                cache[path]=result;
                SetImage(result);
            });
        }
        catch (Exception e) when (e is OperationCanceledException or IOException or ArgumentException or COMException or
            NotSupportedException or UnauthorizedAccessException or System.Security.SecurityException) { }
        finally { if (pending==request) pending=null; }
    }
}
