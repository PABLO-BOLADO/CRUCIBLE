# Export a deck to a silent 1080p MP4 through PowerPoint. Each slide stays on screen for its
# animations plus a reading time from its word count (5 to 22 s).
#   powershell -File video.ps1 <deck.pptx> <absolute output .mp4>
param([string]$Deck, [string]$Out)
$app = New-Object -ComObject PowerPoint.Application
try {
  $p = $app.Presentations.Open((Resolve-Path $Deck).Path, $true, $false, $false)
  $total = 0
  foreach ($s in $p.Slides) {
    $words = 0
    foreach ($sh in $s.Shapes) {
      if ($sh.HasTextFrame -and $sh.TextFrame.HasText) { $words += ($sh.TextFrame.TextRange.Text -split '\s+' | Where-Object { $_ }).Count }
      if ($sh.HasTable) { foreach ($r in $sh.Table.Rows) { foreach ($c in $r.Cells) { $words += ($c.Shape.TextFrame.TextRange.Text -split '\s+' | Where-Object { $_ }).Count } } }
    }
    $anim = $s.TimeLine.MainSequence.Count * 0.26 + 0.6
    $t = [math]::Round([math]::Min(22, [math]::Max(5, $anim + 1.5 + $words / 5.5)), 1)
    $s.SlideShowTransition.AdvanceOnTime = -1
    $s.SlideShowTransition.AdvanceTime = $t
    $total += $t
    "{0}: {1} words, {2}s" -f $s.SlideIndex, $words, $t
  }
  "total ~{0} s" -f [math]::Round($total)
  $p.CreateVideo($Out, $true, 5, 1080, 25, 60)
  while ($p.CreateVideoStatus -eq 1 -or $p.CreateVideoStatus -eq 2) { Start-Sleep -Seconds 5 }
  "status " + $p.CreateVideoStatus
  $p.Close()
} finally { $app.Quit() }
