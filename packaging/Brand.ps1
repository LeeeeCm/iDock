# Convert the actual menu-bar path to PNG-compressed ICO frames. Run with powershell -STA.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationCore,PresentationFramework,WindowsBase
$root=Split-Path $PSScriptRoot
[xml]$art=Get-Content -LiteralPath "$root/src/DockArt.xaml" -Encoding UTF8 -Raw
$mark=[Windows.Media.Geometry]::Parse($art.SelectSingleNode("//*[@*[local-name()='Key']='IDockMark']").Figures)
function New-BrandBrush([string]$color) {
    [Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString($color))
}
function New-BrandFrame([int]$size) {
    $visual=[Windows.Media.DrawingVisual]::new()
    $dc=$visual.RenderOpen()
    $scale=$size/256.0
    $dc.PushTransform([Windows.Media.ScaleTransform]::new($scale,$scale))
    $body=[Windows.Rect]::new(6,6,244,244)
    $fill=[Windows.Media.LinearGradientBrush]::new()
    $fill.StartPoint=[Windows.Point]::new(0.25,0)
    $fill.EndPoint=[Windows.Point]::new(0.7,1)
    foreach($pair in @(@('#56728C',0),@('#22374E',0.46),@('#0B1729',1))){
        $fill.GradientStops.Add([Windows.Media.GradientStop]::new([Windows.Media.ColorConverter]::ConvertFromString($pair[0]),$pair[1]))
    }
    $dc.DrawRoundedRectangle($fill,[Windows.Media.Pen]::new((New-BrandBrush '#807DA7C5'),2),$body,56,56)
    $light=[Windows.Media.RadialGradientBrush]::new()
    $light.Center=[Windows.Point]::new(0.83,0.87)
    $light.GradientOrigin=$light.Center
    $light.RadiusX=0.75
    $light.RadiusY=0.58
    $light.GradientStops.Add([Windows.Media.GradientStop]::new([Windows.Media.ColorConverter]::ConvertFromString('#8E3094AC'),0))
    $light.GradientStops.Add([Windows.Media.GradientStop]::new([Windows.Media.ColorConverter]::ConvertFromString('#003094AC'),1))
    $dc.DrawRoundedRectangle($light,$null,$body,56,56)
    if ($size -ge 40) {
        $dc.DrawRoundedRectangle($null,[Windows.Media.Pen]::new((New-BrandBrush '#46D6F2FF'),2.5),[Windows.Rect]::new(9,9,238,238),53,53)
    }
    # Slightly enlarge the stroke and symbol at notification-area sizes.
    $s=if ($size -le 24) {5.6} else {5.2}
    $line=if ($size -le 24) {2.9} else {2.45}
    $dc.PushTransform([Windows.Media.TranslateTransform]::new(128-18.5*$s,128-5.5*$s))
    $dc.PushTransform([Windows.Media.ScaleTransform]::new($s,$s))
    $pen=[Windows.Media.Pen]::new((New-BrandBrush '#F4FCFF'),$line)
    $pen.LineJoin='Round'
    $dc.DrawGeometry((New-BrandBrush '#184FD4FE'),$pen,$mark)
    $dc.Pop()
    $dc.Pop()
    $dc.Pop()
    $dc.Close()
    $image=[Windows.Media.Imaging.RenderTargetBitmap]::new($size,$size,96,96,[Windows.Media.PixelFormats]::Pbgra32)
    $image.Render($visual)
    $png=[Windows.Media.Imaging.PngBitmapEncoder]::new()
    $png.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($image))
    $stream=[IO.MemoryStream]::new()
    $png.Save($stream)
    $bytes=$stream.ToArray()
    $stream.Dispose()
    return ,$bytes
}
$sizes=16,20,24,28,32,40,48,64,96,128,256
$frames=foreach($size in $sizes){New-BrandFrame $size}
$offset=6+16*$sizes.Count
[void][IO.Directory]::CreateDirectory("$root/src/Assets")
$writer=[IO.BinaryWriter]::new([IO.File]::Create("$root/src/Assets/iDock.ico"))
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    for ($i=0;$i -lt $sizes.Count;$i++) {
        $n=[byte]($sizes[$i]%256)
        $writer.Write([byte[]]@($n,$n,0,0))
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([int]$frames[$i].Length)
        $writer.Write([int]$offset)
        $offset+=$frames[$i].Length
    }
    foreach ($frame in $frames) { $writer.Write([byte[]]$frame) }
} finally { $writer.Dispose() }
$brand=Join-Path $root 'assets/brand'
[void][IO.Directory]::CreateDirectory($brand)
[IO.File]::WriteAllBytes((Join-Path $brand 'iDock.png'),(New-BrandFrame 1024))
[IO.File]::WriteAllBytes((Join-Path $brand 'iDock-256.png'),$frames[$sizes.IndexOf(256)])
if (Test-Path -LiteralPath "$root/.artifacts") {
    foreach ($n in 16,24,256) { [IO.File]::WriteAllBytes("$root/.artifacts/mark-$n.png",$frames[$sizes.IndexOf($n)]) }
}
