# Draws the VIgilante banner (1280x400) and logo (512x512) with GDI+.
# Output: vigilante-banner.png, vigilante-banner.bin (raw 0x00RRGGBB, little endian, top-down), vigilante-logo.png
param([string]$Out = ".")
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = "Stop"
$D = "System.Drawing"

function Col([int]$r, [int]$gr, [int]$b, [int]$a = 255) { [System.Drawing.Color]::FromArgb($a, $r, $gr, $b) }
function Lerp([double]$a, [double]$b, [double]$t) { $a + ($b - $a) * $t }
function Mix($c1, $c2, [double]$t) {
    Col ([int](Lerp $c1[0] $c2[0] $t)) ([int](Lerp $c1[1] $c2[1] $t)) ([int](Lerp $c1[2] $c2[2] $t))
}

$stops = @(
    @{ p = 0.0;  c = @(14, 8, 30) },
    @{ p = 0.45; c = @(62, 22, 96) },
    @{ p = 0.78; c = @(222, 72, 154) },
    @{ p = 1.0;  c = @(255, 176, 112) }
)
function SkyAt([double]$t) {
    $t = [Math]::Max(0, [Math]::Min(1, $t))
    for ($i = 0; $i -lt $stops.Count - 1; $i++) {
        $a = $stops[$i]; $b = $stops[$i + 1]
        if ($t -le $b.p) { return Mix $a.c $b.c (($t - $a.p) / ($b.p - $a.p)) }
    }
    Mix $stops[-1].c $stops[-1].c 0
}

function Frond($g, $brush, [double]$x0, [double]$y0, [double]$deg, [double]$len, [double]$droop) {
    $a = $deg * [Math]::PI / 180
    $up = New-Object System.Collections.Generic.List[System.Drawing.PointF]
    $dn = New-Object System.Collections.Generic.List[System.Drawing.PointF]
    for ($i = 0; $i -le 12; $i++) {
        $t = $i / 12.0
        $cx = $x0 + [Math]::Cos($a) * $len * $t
        $cy = $y0 + [Math]::Sin($a) * $len * $t + $droop * $len * $t * $t
        $w = [Math]::Sin([Math]::PI * $t) * $len * 0.13 + 1
        $nx = -[Math]::Sin($a); $ny = [Math]::Cos($a)
        $up.Add((New-Object System.Drawing.PointF([single]($cx + $nx * $w), [single]($cy + $ny * $w))))
        $dn.Add((New-Object System.Drawing.PointF([single]($cx - $nx * $w), [single]($cy - $ny * $w))))
    }
    $dn.Reverse()
    $pts = New-Object System.Collections.Generic.List[System.Drawing.PointF]
    $pts.AddRange($up); $pts.AddRange($dn)
    $g.FillPolygon($brush, $pts.ToArray())
}

function Palm($g, [double]$bx, [double]$by, [double]$tx, [double]$ty, [double]$lean, [double]$scale) {
    $dark = Col 12 7 26
    $pen = New-Object System.Drawing.Pen($dark, [single](13 * $scale))
    $pen.StartCap = "Round"; $pen.EndCap = "Round"
    $mx = ($bx + $tx) / 2 + $lean
    $my = ($by + $ty) / 2
    $g.DrawBezier($pen, [single]$bx, [single]$by, [single]($mx), [single]($by - ($by - $ty) * 0.2), [single]($mx), [single]($ty + ($by - $ty) * 0.25), [single]$tx, [single]$ty)
    $brush = New-Object System.Drawing.SolidBrush($dark)
    foreach ($f in @(-172, -146, -118, -92, -64, -36, -8, 18, 164)) {
        $len = (118 + (($f * 7) % 23)) * $scale
        $droop = if ($f -gt 0 -or $f -lt -150) { 0.9 } else { 0.55 }
        Frond $g $brush $tx $ty $f $len $droop
    }
    $g.FillEllipse($brush, [single]($tx - 9 * $scale), [single]($ty - 5 * $scale), [single](18 * $scale), [single](16 * $scale))
}

function TitleFamily {
    foreach ($n in @("Bahnschrift SemiBold Condensed", "Bahnschrift", "Impact", "Arial Black")) {
        try { return New-Object System.Drawing.FontFamily($n) } catch { }
    }
    [System.Drawing.FontFamily]::GenericSansSerif
}

function Title($g, [string]$text, [double]$em, $rect) {
    $fam = TitleFamily
    $sf = New-Object System.Drawing.StringFormat
    $sf.Alignment = "Center"; $sf.LineAlignment = "Center"
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath([System.Drawing.Drawing2D.FillMode]::Winding)
    $path.AddString($text, $fam, 0, [single]$em, $rect, $sf)
    $shadow = $path.Clone()
    $m = New-Object System.Drawing.Drawing2D.Matrix
    $m.Translate(7, 8); $shadow.Transform($m)
    $cy = New-Object System.Drawing.SolidBrush((Col 92 235 255 235))
    $g.FillPath($cy, $shadow)
    $edge = New-Object System.Drawing.Pen((Col 255 79 163), [single]($em * 0.1))
    $edge.LineJoin = "Round"
    $g.DrawPath($edge, $path)
    $edge2 = New-Object System.Drawing.Pen((Col 28 10 48), [single]($em * 0.05))
    $edge2.LineJoin = "Round"
    $g.DrawPath($edge2, $path)
    $b = $path.GetBounds()
    $fill = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF($b.X, $b.Y)), (New-Object System.Drawing.PointF($b.X, $b.Bottom)),
        (Col 255 255 255), (Col 255 196 226))
    $g.FillPath($fill, $path)
}

function Sun($g, [double]$cx, [double]$cy, [double]$r, [double]$clipBottom, $stripeColorFn) {
    $rect = New-Object System.Drawing.RectangleF([single]($cx - $r), [single]($cy - $r), [single](2 * $r), [single](2 * $r))
    $br = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF([single]$cx, [single]($cy - $r))),
        (New-Object System.Drawing.PointF([single]$cx, [single]($cy + $r))),
        (Col 255 92 170), (Col 255 190 96))
    $g.FillEllipse($br, $rect)
    for ($i = 0; $i -lt 8; $i++) {
        $y = $cy - $r * 0.12 + $i * ($r * 0.095)
        $h = 2 + $i * 1.1
        if ($y -lt $clipBottom) {
            $g.FillRectangle((New-Object System.Drawing.SolidBrush((& $stripeColorFn $y))), [single]($cx - $r - 2), [single]$y, [single](2 * $r + 4), [single]$h)
        }
    }
}

# ---------------- banner ----------------
$CanvasW = 1280; $CanvasH = 400; $hz = 272
$bmp = New-Object System.Drawing.Bitmap $CanvasW, $CanvasH, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = "AntiAlias"; $g.TextRenderingHint = "AntiAliasGridFit"; $g.InterpolationMode = "HighQualityBicubic"

# sky
$sky = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF(0, 0)), (New-Object System.Drawing.PointF(0, [single]$hz)), (Col 14 8 30), (Col 255 176 112))
$cb = New-Object System.Drawing.Drawing2D.ColorBlend 4
$cb.Positions = [single[]](0.0, 0.45, 0.78, 1.0)
$cb.Colors = [System.Drawing.Color[]]@((Col 14 8 30), (Col 62 22 96), (Col 222 72 154), (Col 255 176 112))
$sky.InterpolationColors = $cb
$g.FillRectangle($sky, 0, 0, $CanvasW, $hz + 1)

# stars
$rnd = New-Object System.Random 5
for ($i = 0; $i -lt 70; $i++) {
    $x = $rnd.Next(0, $CanvasW); $y = $rnd.Next(0, 150)
    $g.FillRectangle((New-Object System.Drawing.SolidBrush((Col 255 255 255 ($rnd.Next(60, 170))))), $x, $y, 2, 2)
}

# sun, clipped to the sky
$g.SetClip((New-Object System.Drawing.Rectangle(0, 0, $CanvasW, $hz)))
Sun $g 640 250 150 $hz { param($y) SkyAt ($y / $hz) }
$g.ResetClip()

# skyline
$rnd = New-Object System.Random 11
$x = 300
while ($x -lt 990) {
    $bw = $rnd.Next(26, 54); $bh = $rnd.Next(30, 92)
    if ($x -gt 540 -and $x -lt 740) { $bh = [Math]::Min($bh, 26) }
    $g.FillRectangle((New-Object System.Drawing.SolidBrush((Col 24 12 48))), $x, $hz - $bh, $bw, $bh + 1)
    for ($wy = $hz - $bh + 8; $wy -lt $hz - 6; $wy += 11) {
        for ($wx = $x + 5; $wx -lt $x + $bw - 6; $wx += 9) {
            if ($rnd.Next(0, 5) -eq 0) {
                $wc = if ($rnd.Next(0, 3) -eq 0) { Col 255 110 190 210 } else { Col 92 235 255 200 }
                $g.FillRectangle((New-Object System.Drawing.SolidBrush($wc)), $wx, $wy, 3, 4)
            }
        }
    }
    $x += $bw + $rnd.Next(-4, 7)
}

# sea
$sea = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF(0, [single]$hz)), (New-Object System.Drawing.PointF(0, [single]$CanvasH)), (Col 70 28 108), (Col 10 6 22))
$g.FillRectangle($sea, 0, $hz, $CanvasW, $CanvasH - $hz)
$g.FillRectangle((New-Object System.Drawing.SolidBrush((Col 255 150 200 230))), 0, $hz, $CanvasW, 2)
$rnd = New-Object System.Random 3
for ($i = 0; $i -lt 16; $i++) {
    $y = $hz + 8 + $i * 8
    $w = 230 - $i * 11 + $rnd.Next(-14, 14)
    $a = [Math]::Max(30, 170 - $i * 10)
    $g.FillRectangle((New-Object System.Drawing.SolidBrush((Col 255 110 180 $a))), [single](640 - $w / 2), $y, [single]$w, 3)
    $w2 = $w * 0.45
    $g.FillRectangle((New-Object System.Drawing.SolidBrush((Col 92 235 255 ([int]($a * 0.6))))), [single](640 - $w2 / 2 + $rnd.Next(-30, 30)), $y + 4, [single]$w2, 2)
}

# palms
Palm $g 78 410 168 138 -34 1.0
Palm $g 250 410 296 236 -16 0.62
Palm $g 1208 410 1118 150 38 1.0
Palm $g 1040 410 998 246 18 0.58

# vignette
$vg = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF(0, [single]($CanvasH - 70))), (New-Object System.Drawing.PointF(0, [single]$CanvasH)), (Col 17 13 28 0), (Col 17 13 28 255))
$g.FillRectangle($vg, 0, $CanvasH - 70, $CanvasW, 70)

# title and line
Title $g "VIgilante" 168 (New-Object System.Drawing.RectangleF(0, 22, $CanvasW, 210))
$f = New-Object System.Drawing.Font("Segoe UI Semibold", 15, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$sf = New-Object System.Drawing.StringFormat; $sf.Alignment = "Center"
$g.DrawString("XBOX SERIES  " + [char]0x00B7 + "  DIRECT3D 12  " + [char]0x00B7 + "  GOONS ON PATROL", $f, (New-Object System.Drawing.SolidBrush((Col 232 226 244 215))), (New-Object System.Drawing.RectangleF(0, 296, $CanvasW, 26)), $sf)
$g.Dispose()
$bmp.Save((Join-Path $Out "vigilante-banner.png"), [System.Drawing.Imaging.ImageFormat]::Png)

# raw pixels: 0x00RRGGBB little-endian, top-down
$rect = New-Object System.Drawing.Rectangle(0, 0, $CanvasW, $CanvasH)
$data = $bmp.LockBits($rect, "ReadOnly", [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$bytes = New-Object byte[] ($CanvasW * $CanvasH * 4)
[System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
$bmp.UnlockBits($data)
for ($i = 3; $i -lt $bytes.Length; $i += 4) { $bytes[$i] = 0 }
[System.IO.File]::WriteAllBytes((Join-Path $Out "vigilante-banner.bin"), $bytes)
$bmp.Dispose()

# ---------------- logo ----------------
$S = 512
$lb = New-Object System.Drawing.Bitmap $S, $S, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($lb)
$g.SmoothingMode = "AntiAlias"; $g.TextRenderingHint = "AntiAliasGridFit"
$bg = Col 17 13 28
$g.FillEllipse((New-Object System.Drawing.SolidBrush($bg)), 6, 6, 500, 500)
$ring = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF(0, 0)), (New-Object System.Drawing.PointF(512, 512)), (Col 255 79 163), (Col 92 235 255))
$g.DrawEllipse((New-Object System.Drawing.Pen($ring, 12)), 12, 12, 488, 488)
$g.SetClip((New-Object System.Drawing.Rectangle(0, 0, $S, 380)))
Sun $g 256 262 190 380 { param($y) Col 17 13 28 }
$g.ResetClip()
# the palms' little horizon line
$g.FillRectangle((New-Object System.Drawing.SolidBrush((Col 255 150 200 230))), 70, 380, 372, 4)
Title $g "VI" 230 (New-Object System.Drawing.RectangleF(0, 120, $S, 250))
$f2 = New-Object System.Drawing.Font("Segoe UI Semibold", 30, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$sf2 = New-Object System.Drawing.StringFormat; $sf2.Alignment = "Center"
$g.DrawString("GILANTE", $f2, (New-Object System.Drawing.SolidBrush((Col 232 226 244))), (New-Object System.Drawing.RectangleF(0, 396, $S, 44)), $sf2)
$g.Dispose()
$lb.Save((Join-Path $Out "vigilante-logo.png"), [System.Drawing.Imaging.ImageFormat]::Png)
$lb.Dispose()
Write-Output "done"
