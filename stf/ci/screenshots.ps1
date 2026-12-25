$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$out = $env:STF_SHOT_DIR
New-Item -ItemType Directory -Path $out -Force | Out-Null
$root = Join-Path $env:RUNNER_TEMP 'StF 畫面'
$scans = Join-Path $root 'scans'
$data = Join-Path $root 'data'
New-Item -ItemType Directory -Path $scans, $data -Force | Out-Null
& $exe --write-samples $scans | Out-Host

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $exe
$psi.UseShellExecute = $false
$psi.RedirectStandardError = $true
$psi.Environment['STF_DATA_DIR'] = $data
$psi.Environment['STF_SCAN_FOLDER'] = $scans
$psi.Environment['STF_DEMO'] = '1'
$psi.Environment['STF_CI_SCREENSHOTS'] = $out
$p = [System.Diagnostics.Process]::Start($psi)
if (-not $p.WaitForExit(120000)) {
  $p.Kill()
  throw 'StF screenshot mode did not finish'
}
$err = $p.StandardError.ReadToEnd()
if ($err) { Write-Host $err }
if ($p.ExitCode -ne 0) { throw "StF screenshot mode exited with $($p.ExitCode)" }

foreach ($name in @('01-main.png', '02-setup-ricoh.png', '03-preview.png', '05-health.png')) {
  $path = Join-Path $out $name
  if (-not (Test-Path -LiteralPath $path)) { throw "missing screenshot $name" }
  if ((Get-Item -LiteralPath $path).Length -lt 1000) { throw "screenshot too small: $name" }
}

# Confirm Traditional Chinese can be drawn with a font that ships on Windows.
$fontCheck = Join-Path $out '04-chinese-font.png'
Add-Type -AssemblyName System.Drawing
$bmp = New-Object System.Drawing.Bitmap 640, 120
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::White)
$font = New-Object System.Drawing.Font 'Microsoft JhengHei', 22
$g.DrawString('StF 掃描到資料夾', $font, [System.Drawing.Brushes]::Black, 20, 35)
$bmp.Save($fontCheck, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose(); $font.Dispose()
Write-Host 'SCREENSHOTS_OK'
