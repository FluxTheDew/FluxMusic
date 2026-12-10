# flux.ico üretir (16–256 px). Kaynak: ../dist/icons/*.png; olmayan boylar 256'dan küçültülür.
# Küçük boylar BMP, 256 PNG olarak yazılır (her Windows sürümü ve .NET bunu okur).
# Kullanım: powershell -ExecutionPolicy Bypass -File make-icon.ps1
Add-Type -AssemblyName System.Drawing
$icons = Join-Path $PSScriptRoot '..\dist\icons'
$sizes = 16, 20, 24, 32, 40, 48, 64, 256
$big = [System.Drawing.Bitmap]::FromFile((Join-Path $icons '256.png'))
$entries = @()
foreach ($n in $sizes) {
    $exact = Join-Path $icons "$n.png"
    if ($n -eq 256) { $entries += , @($n, [System.IO.File]::ReadAllBytes($exact)); continue }
    $bmp = New-Object System.Drawing.Bitmap $n, $n, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'; $g.CompositingQuality = 'HighQuality'
    $src = if (Test-Path $exact) { [System.Drawing.Bitmap]::FromFile($exact) } else { $big }
    $g.DrawImage($src, (New-Object System.Drawing.Rectangle 0, 0, $n, $n))
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $w = New-Object System.IO.BinaryWriter $ms
    $w.Write([int]40); $w.Write([int]$n); $w.Write([int]($n * 2)); $w.Write([int16]1); $w.Write([int16]32)
    $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0)
    for ($y = $n - 1; $y -ge 0; $y--) { for ($x = 0; $x -lt $n; $x++) { $w.Write([int]$bmp.GetPixel($x, $y).ToArgb()) } }
    $row = [int]([math]::Ceiling($n / 32.0) * 4)
    $w.Write((New-Object byte[] ($row * $n)))
    $w.Flush()
    $entries += , @($n, $ms.ToArray())
    $bmp.Dispose()
}
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$entries.Count)
$offset = 6 + 16 * $entries.Count
foreach ($e in $entries) {
    $n = $e[0]; $data = $e[1]
    $w.Write([byte]($n % 256)); $w.Write([byte]($n % 256)); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]$data.Length); $w.Write([int]$offset)
    $offset += $data.Length
}
foreach ($e in $entries) { $w.Write([byte[]]$e[1]) }
$w.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'flux.ico'), $out.ToArray())
"flux.ico: $($out.Length) bayt, $($entries.Count) boy"
