# Convert the actual menu-bar path to PNG-compressed ICO frames. Run with powershell -STA.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationCore,PresentationFramework,WindowsBase
$root=Split-Path $PSScriptRoot
[xml]$art=Get-Content -LiteralPath "$root/src/DockArt.xaml" -Encoding UTF8 -Raw
$mark=[Windows.Media.Geometry]::Parse($art.SelectSingleNode("//*[@*[local-name()='Key']='IDockMark']").Figures)
function New-BrandFrame([int]$size) {
    $visual=[Windows.Media.DrawingVisual]::new()
    $dc=$visual.RenderOpen()
    $scale=$size/256.0
    $dc.PushTransform([Windows.Media.ScaleTransform]::new($scale,$scale))
    $body=[Windows.Rect]::new(6,6,244,244)
    $dc.DrawRoundedRectangle([Windows.Media.Brushes]::Black,$null,$body,56,56)
    # Slightly enlarge the stroke and symbol at notification-area sizes.
    $s=if ($size -le 24) {5.6} else {5.2}
    $line=if ($size -le 24) {2.9} else {2.45}
    $dc.PushTransform([Windows.Media.TranslateTransform]::new(128-18.5*$s,128-5.5*$s))
    $dc.PushTransform([Windows.Media.ScaleTransform]::new($s,$s))
    $pen=[Windows.Media.Pen]::new([Windows.Media.Brushes]::White,$line)
    $pen.LineJoin='Round'
    $dc.DrawGeometry($null,$pen,$mark)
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
