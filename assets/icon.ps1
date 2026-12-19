# Render the keycap at multiple native sizes, with a heavier waveform for the tray.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
function Add-KeycapLayer($graphics, $x, $y, $width, $height, $radius, $color) {
    $path = [Drawing.Drawing2D.GraphicsPath]::new()
    $d = $radius * 2
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc(($x + $width - $d), $y, $d, $d, 270, 90)
    $path.AddArc(($x + $width - $d), ($y + $height - $d), $d, $d, 0, 90)
    $path.AddArc($x, ($y + $height - $d), $d, $d, 90, 90)
    $path.CloseFigure()
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($color))
    $graphics.FillPath($brush, $path)
    $brush.Dispose()
    $path.Dispose()
}
$sizes = 16,20,24,32,40,48,64,128,256
$output = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($output)
$writer.Write([uint16]0)
$writer.Write([uint16]1)
$writer.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($size in $sizes) {
    $bitmap = [Drawing.Bitmap]::new($size, $size)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.ScaleTransform(($size / 64), ($size / 64))
    Add-KeycapLayer $g 1 5 62 55 14 '#112A34'
    Add-KeycapLayer $g 3 6 58 51 12 '#21998E'
    Add-KeycapLayer $g 4 5 56 44 11 '#68EFCD'
    Add-KeycapLayer $g 9 8 46 2 1 '#B3FFE6'
    $heights = 10,22,32,18,10
    $width = if ($size -le 24) { 5.5 } else { 5 }
    for ($i = 0; $i -lt 5; $i++) {
        $h = $heights[$i]
        Add-KeycapLayer $g (14 + 9*$i - $width/2) (27 - $h/2) $width $h ($width/2) '#0E2630'
    }
    $png = [IO.MemoryStream]::new()
    $bitmap.Save($png, [Drawing.Imaging.ImageFormat]::Png)
    $writer.Write([byte]($size % 256))
    $writer.Write([byte]($size % 256))
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([int]$png.Length)
    $writer.Write([int]$offset)
    $pos = $output.Position
    $output.Position = $offset
    $writer.Write($png.ToArray())
    $offset += $png.Length
    $output.Position = $pos
    $png.Dispose()
    $g.Dispose()
    $bitmap.Dispose()
}
[IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'app.ico'), $output.ToArray())
$writer.Dispose()
