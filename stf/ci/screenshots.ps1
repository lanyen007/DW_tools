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

foreach ($name in @('01-main.png', '02-setup-ricoh.png', '03-preview.png', '05-health.png', '06-receive-new.png')) {
  $path = Join-Path $out $name
  if (-not (Test-Path -LiteralPath $path)) { throw "missing screenshot $name" }
  if ((Get-Item -LiteralPath $path).Length -lt 1000) { throw "screenshot too small: $name" }
}

# Second launch shows the receive page after a share already exists.
$reuseFolder = Join-Path $root 'reuse-scans'
New-Item -ItemType Directory -Path $reuseFolder -Force | Out-Null
cmd /c "net share SCAN /delete /y" | Out-Null
$shareOut = cmd /c "net share SCAN=`"$reuseFolder`" /GRANT:Everyone,FULL"
Write-Host $shareOut
$reuseData = Join-Path $root 'reuse-data'
New-Item -ItemType Directory -Path $reuseData -Force | Out-Null
$psi2 = New-Object System.Diagnostics.ProcessStartInfo
$psi2.FileName = $exe
$psi2.UseShellExecute = $false
$psi2.RedirectStandardError = $true
$psi2.Environment['STF_DATA_DIR'] = $reuseData
$psi2.Environment['STF_SCAN_FOLDER'] = $reuseFolder
$psi2.Environment['STF_CI_SCREENSHOTS'] = $out
$psi2.Environment['STF_SHOT_REUSE'] = '1'
$psi2.Environment['STF_UI_PAGE'] = 'receive'
$p2 = [System.Diagnostics.Process]::Start($psi2)
if (-not $p2.WaitForExit(60000)) {
  $p2.Kill()
  throw 'StF reuse screenshot mode did not finish'
}
cmd /c "net share SCAN /delete /y" | Out-Null
$reuseShot = Join-Path $out '07-receive-reuse.png'
if (-not (Test-Path -LiteralPath $reuseShot)) { throw 'missing screenshot 07-receive-reuse.png' }
if ((Get-Item -LiteralPath $reuseShot).Length -lt 1000) { throw 'reuse screenshot too small' }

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
