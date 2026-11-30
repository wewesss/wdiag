param([string]$Out = (Join-Path $PSScriptRoot '..\app'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$sizes = 16, 20, 24, 32, 48

function New-Frame([int]$size, [bool]$badge) {
  $scale = 8
  $big = $size * $scale
  $bmp = New-Object System.Drawing.Bitmap $big, $big, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = 'AntiAlias'
  $g.Clear([System.Drawing.Color]::Transparent)
  $bg = New-Object System.Drawing.Drawing2D.GraphicsPath
  $r = $big * 0.22
  $d = $r * 2
  $bg.AddArc(0, 0, $d, $d, 180, 90)
  $bg.AddArc($big - $d, 0, $d, $d, 270, 90)
  $bg.AddArc($big - $d, $big - $d, $d, $d, 0, 90)
  $bg.AddArc(0, $big - $d, $d, $d, 90, 90)
  $bg.CloseFigure()
  $g.FillPath((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 51, 65, 85))), $bg)
  $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::White), ($big * 0.09)
  $pen.StartCap = 'Round'
  $pen.EndCap = 'Round'
  $g.DrawEllipse($pen, $big * 0.20, $big * 0.20, $big * 0.40, $big * 0.40)
  $g.DrawLine($pen, $big * 0.54, $big * 0.54, $big * 0.78, $big * 0.78)
  if ($badge) {
    $br = $big * 0.30
    $g.FillEllipse((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 245, 158, 11))), $big - $br - $big * 0.02, $big * 0.02, $br, $br)
  }
  $g.Dispose()
  $small = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g2 = [System.Drawing.Graphics]::FromImage($small)
  $g2.InterpolationMode = 'HighQualityBicubic'
  $g2.PixelOffsetMode = 'HighQuality'
  $g2.DrawImage($bmp, 0, 0, $size, $size)
  $g2.Dispose()
  $bmp.Dispose()
  $ms = New-Object System.IO.MemoryStream
  $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
  $small.Dispose()
  , $ms.ToArray()
}

function Write-Ico([string]$path, [bool]$badge) {
  $frames = @($sizes | ForEach-Object { , (New-Frame $_ $badge) })
  $ms = New-Object System.IO.MemoryStream
  $w = New-Object System.IO.BinaryWriter $ms
  $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
  $offset = 6 + 16 * $sizes.Count
  for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $w.Write([byte]$s); $w.Write([byte]$s); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$frames[$i].Length); $w.Write([uint32]$offset)
    $offset += $frames[$i].Length
  }
  foreach ($f in $frames) { $w.Write($f) }
  $w.Flush()
  [System.IO.File]::WriteAllBytes($path, $ms.ToArray())
}

Write-Ico (Join-Path $Out 'wdiag.ico') $false
Write-Ico (Join-Path $Out 'wdiag-update.ico') $true
