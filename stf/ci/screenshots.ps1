$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$exe = $env:STF_EXE
$out = $env:STF_SHOT_DIR
New-Item -ItemType Directory -Path $out -Force | Out-Null
$root = Join-Path $env:RUNNER_TEMP 'StF 畫面'
$scans = Join-Path $root 'scans'
$data = Join-Path $root 'data'
New-Item -ItemType Directory -Path $scans, $data -Force | Out-Null
& $exe --write-samples $scans | Out-Host

function Capture-Window([string]$Path) {
  Start-Sleep -Seconds 3
  $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
  $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose()
  $bmp.Dispose()
}

function Start-Ui([string]$Page) {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.UseShellExecute = $false
  $psi.Environment['STF_DATA_DIR'] = $data
  $psi.Environment['STF_SCAN_FOLDER'] = $scans
  $psi.Environment['STF_DEMO'] = '1'
  $psi.Environment['STF_UI_PAGE'] = $Page
  return [System.Diagnostics.Process]::Start($psi)
}

$pages = @(
  @{ Name = 'main'; File = '01-main.png' },
  @{ Name = 'setup-ricoh'; File = '02-setup-ricoh.png' },
  @{ Name = 'preview'; File = '03-preview.png' }
)
foreach ($page in $pages) {
  $p = Start-Ui $page.Name
  try {
    $deadline = (Get-Date).AddSeconds(20)
    while (-not $p.HasExited -and $p.MainWindowHandle -eq 0 -and (Get-Date) -lt $deadline) {
      Start-Sleep -Milliseconds 300
      $p.Refresh()
    }
    if ($p.HasExited) { throw "StF exited before showing $($page.Name)" }
    Start-Sleep -Seconds 4
    Capture-Window (Join-Path $out $page.File)
  } finally {
    if (-not $p.HasExited) { $p.Kill() }
    Start-Sleep -Seconds 1
  }
}

# Confirm the bundled Traditional Chinese font can draw the product title.
$fontCheck = Join-Path $out '04-chinese-font.png'
$bmp = New-Object System.Drawing.Bitmap 640, 120
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::White)
$font = New-Object System.Drawing.Font 'Microsoft JhengHei', 22
$g.DrawString('StF 掃描到資料夾', $font, [System.Drawing.Brushes]::Black, 20, 35)
$bmp.Save($fontCheck, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose(); $font.Dispose()
Write-Host 'SCREENSHOTS_OK'
