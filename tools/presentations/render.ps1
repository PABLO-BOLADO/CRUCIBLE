# Render every slide of a deck to PNG with PowerPoint itself, for review.
#   powershell -File render.ps1 <deck.pptx> <output folder> [width]
param([string]$Deck, [string]$Out, [int]$Width = 1600)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Get-ChildItem $Out -Filter "slide-*.png" | Remove-Item
$app = New-Object -ComObject PowerPoint.Application
try {
  $p = $app.Presentations.Open((Resolve-Path $Deck).Path, $true, $false, $false)
  $h = [int]($Width * $p.PageSetup.SlideHeight / $p.PageSetup.SlideWidth)
  foreach ($s in $p.Slides) { $s.Export((Join-Path (Resolve-Path $Out).Path ("slide-{0:D2}.png" -f $s.SlideIndex)), "PNG", $Width, $h) }
  $p.Close()
} finally { $app.Quit() }
