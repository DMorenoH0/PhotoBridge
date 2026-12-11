# Generates the PhotoBridge source icon (1024x1024 PNG) with System.Drawing.
# Run: powershell -ExecutionPolicy Bypass -File scripts/generate-icon.ps1
Add-Type -AssemblyName System.Drawing

$size = 1024
$bmp = New-Object System.Drawing.Bitmap($size, $size)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.Clear([System.Drawing.Color]::Transparent)

function New-RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

# Background rounded square with a diagonal gradient.
$bg = New-RoundedPath 32 32 960 960 208
$grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.Point(0, 0)),
    (New-Object System.Drawing.Point($size, $size)),
    [System.Drawing.Color]::FromArgb(255, 12, 92, 173),
    [System.Drawing.Color]::FromArgb(255, 32, 190, 160))
$g.FillPath($grad, $bg)

# Photo card.
$card = New-RoundedPath 214 196 596 456 56
$g.FillPath([System.Drawing.Brushes]::White, $card)

# Image area inside the card.
$inner = New-RoundedPath 262 244 500 300 28
$imgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.Point(262, 244)),
    (New-Object System.Drawing.Point(762, 544)),
    [System.Drawing.Color]::FromArgb(255, 232, 246, 255),
    [System.Drawing.Color]::FromArgb(255, 198, 232, 225))
$g.FillPath($imgBrush, $inner)

# Sun.
$g.FillEllipse([System.Drawing.Brushes]::White, 620, 300, 92, 92)

# Mountains inside the photo area (clipped to the inner rect).
$g.SetClip($inner)
$m1 = New-Object System.Drawing.Drawing2D.GraphicsPath
$m1.AddPolygon(@(
    (New-Object System.Drawing.Point(262, 544)),
    (New-Object System.Drawing.Point(430, 350)),
    (New-Object System.Drawing.Point(560, 544))))
$m1.CloseFigure()
$g.FillPath((New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 12, 92, 173))), $m1)

$m2 = New-Object System.Drawing.Drawing2D.GraphicsPath
$m2.AddPolygon(@(
    (New-Object System.Drawing.Point(470, 544)),
    (New-Object System.Drawing.Point(620, 396)),
    (New-Object System.Drawing.Point(762, 544))))
$m2.CloseFigure()
$g.FillPath((New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 20, 132, 168))), $m2)
$g.ResetClip()

# Bridge: deck plus arch below the card.
$deck = New-RoundedPath 214 730 596 54 27
$g.FillPath([System.Drawing.Brushes]::White, $deck)

$archPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(235, 255, 255, 255), 46)
$archPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$archPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
$g.DrawArc($archPen, 262, 640, 500, 300, 200, 140)

# Cable stays.
$cablePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(185, 255, 255, 255), 18)
$cablePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$cablePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
$cables = @(
    @(420, 710, 372, 790),
    @(512, 700, 512, 790),
    @(604, 710, 652, 790)
)
foreach ($c in $cables) {
    $g.DrawLine($cablePen, $c[0], $c[1], $c[2], $c[3])
}

$g.Dispose()

New-Item -ItemType Directory -Force assets | Out-Null
$out = Join-Path (Get-Location) "assets/icon-source.png"
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Host "Wrote $out"

