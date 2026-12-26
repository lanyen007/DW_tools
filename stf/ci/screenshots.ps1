$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
if (-not $exe -or -not (Test-Path -LiteralPath $exe)) { throw 'StF.exe is missing, screenshots cannot run' }
$out = $env:STF_SHOT_DIR
New-Item -ItemType Directory -Path $out -Force | Out-Null
$root = Join-Path $env:RUNNER_TEMP 'StF 畫面'
$scans = Join-Path $root 'scans'
New-Item -ItemType Directory -Path $scans -Force | Out-Null
& $exe --write-samples $scans | Out-Host

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class StFCap {
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder name, int max);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, System.Text.StringBuilder text, int max);
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
}
"@
$script:ShotHwnd = [IntPtr]::Zero
function Find-StFWindow([int]$ProcessId) {
  $script:ShotHwnd = [IntPtr]::Zero
  $callback = [StFCap+EnumProc]{
    param([IntPtr]$hWnd, [IntPtr]$lParam)
    $windowPid = 0
    [void][StFCap]::GetWindowThreadProcessId($hWnd, [ref]$windowPid)
    if ($windowPid -ne $ProcessId) { return $true }
    $title = New-Object System.Text.StringBuilder 256
    [void][StFCap]::GetWindowText($hWnd, $title, $title.Capacity)
    if ($title.ToString() -ne 'StF 掃描到資料夾') { return $true }
    $class = New-Object System.Text.StringBuilder 64
    [void][StFCap]::GetClassName($hWnd, $class, $class.Capacity)
    if ($class.ToString() -eq '#32770') { return $true }
    $rect = New-Object StFCap+RECT
    [void][StFCap]::GetWindowRect($hWnd, [ref]$rect)
    if (($rect.Right - $rect.Left) -lt 400 -or ($rect.Bottom - $rect.Top) -lt 300) { return $true }
    $script:ShotHwnd = $hWnd
    return $false
  }
  [void][StFCap]::EnumWindows($callback, [IntPtr]::Zero)
  return $script:ShotHwnd
}

function Save-Window([System.Diagnostics.Process]$Proc, [string]$Path, [string]$DataDir) {
  $ready = Join-Path $DataDir 'gui-ready.txt'
  $deadline = (Get-Date).AddSeconds(25)
  while ((Get-Date) -lt $deadline) {
    $Proc.Refresh()
    if ($Proc.HasExited) { throw "StF exited before screenshot $Path" }
    if ((Test-Path -LiteralPath $ready) -and (Find-StFWindow $Proc.Id) -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 250
  }
  if (-not (Test-Path -LiteralPath $ready)) { throw "StF did not finish its first update for $Path" }
  $hwnd = Find-StFWindow $Proc.Id
  if ($hwnd -eq [IntPtr]::Zero) { throw "StF window missing for $Path" }
  $class = New-Object System.Text.StringBuilder 64
  [void][StFCap]::GetClassName($hwnd, $class, $class.Capacity)
  if ($class.ToString() -eq '#32770') { throw "screenshot $Path captured a message box, not the StF window" }
  Start-Sleep -Seconds 2
  $hwnd = Find-StFWindow $Proc.Id
  if ($hwnd -eq [IntPtr]::Zero) { throw "StF window disappeared before $Path" }
  [void][StFCap]::SetForegroundWindow($hwnd)
  $rect = New-Object StFCap+RECT
  if (-not [StFCap]::GetWindowRect($hwnd, [ref]$rect)) { throw "GetWindowRect failed for $Path" }
  $w = [Math]::Max(1, $rect.Right - $rect.Left)
  $h = [Math]::Max(1, $rect.Bottom - $rect.Top)
  if ($w -lt 400 -or $h -lt 300) { throw "screenshot $Path window is too small: ${w}x${h}" }
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $hdc = $g.GetHdc()
  $ok = [StFCap]::PrintWindow($hwnd, $hdc, 2)
  $g.ReleaseHdc($hdc)
  $g.Dispose()
  if (-not $ok) { throw "PrintWindow failed for $Path" }
  $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  if ((Get-Item -LiteralPath $Path).Length -lt 1000) { throw "screenshot too small: $Path" }
}

function Capture-Page([string]$Name, [string]$Page, [string]$Theme, [string]$Window, [string]$Scale) {
  $shotData = Join-Path $root ("shot-" + $Name)
  New-Item -ItemType Directory -Path $shotData -Force | Out-Null
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.UseShellExecute = $false
  $psi.RedirectStandardError = $true
  $psi.Environment['STF_DATA_DIR'] = $shotData
  $psi.Environment['STF_SCAN_FOLDER'] = $scans
  $psi.Environment['STF_DEMO'] = '1'
  $psi.Environment['STF_SHOT_HOLD'] = '1'
  $psi.Environment['STF_UI_PAGE'] = $Page
  $psi.Environment['STF_THEME'] = $Theme
  $psi.Environment['STF_CI_SCREENSHOTS'] = $shotData
  if ($Window) { $psi.Environment['STF_WINDOW'] = $Window }
  if ($Scale) { $psi.Environment['STF_UI_SCALE'] = $Scale }
  $proc = [System.Diagnostics.Process]::Start($psi)
  try {
    Save-Window $proc (Join-Path $out $Name) $shotData
  } finally {
    if (-not $proc.HasExited) { $proc.Kill(); $proc.WaitForExit(5000) | Out-Null }
  }
}

Capture-Page '01-main.png' 'main' 'light' '' ''
Capture-Page '02-setup-ricoh.png' 'setup-ricoh' 'light' '' ''
Capture-Page '03-preview.png' 'preview' 'light' '' ''
Capture-Page '05-health.png' 'health' 'light' '' ''
Capture-Page '06-receive-new.png' 'receive' 'dark' '' ''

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
$psi2.Environment['STF_DATA_DIR'] = $reuseData
$psi2.Environment['STF_SCAN_FOLDER'] = $reuseFolder
$psi2.Environment['STF_SHOT_HOLD'] = '1'
$psi2.Environment['STF_UI_PAGE'] = 'receive'
$psi2.Environment['STF_CI_SCREENSHOTS'] = $reuseData
$p2 = [System.Diagnostics.Process]::Start($psi2)
try {
  Save-Window $p2 (Join-Path $out '07-receive-reuse.png') $reuseData
} finally {
  if (-not $p2.HasExited) { $p2.Kill(); $p2.WaitForExit(5000) | Out-Null }
  cmd /c "net share SCAN /delete /y" | Out-Null
}

Capture-Page '08-receive-light.png' 'receive' 'light' '' ''
Capture-Page '09-pdf-light.png' 'pdf' 'light' '' ''
Capture-Page '10-pdf-dark.png' 'pdf' 'dark' '' ''
Capture-Page '11-main-narrow.png' 'main' 'light' 'narrow' ''
Capture-Page '12-main-dark.png' 'main' 'dark' '' ''
Capture-Page '13-main-scale-125.png' 'main' 'light' '' '1.25'
Capture-Page '14-main-scale-150.png' 'main' 'light' '' '1.5'
Capture-Page '15-pdf-narrow.png' 'pdf' 'light' 'narrow' ''
Capture-Page '16-help.png' 'help' 'light' 'narrow' ''
Capture-Page '17-setup-sharp.png' 'setup-sharp' 'light' '' ''
Capture-Page '18-setup-fuji-dark.png' 'setup-fuji' 'dark' '' ''
Capture-Page '19-setup-ricoh-dark.png' 'setup-ricoh' 'dark' 'narrow' ''

$fontCheck = Join-Path $out '04-chinese-font.png'
$bmp = New-Object System.Drawing.Bitmap 640, 120
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::White)
$font = New-Object System.Drawing.Font 'Microsoft JhengHei', 22
$g.DrawString('StF 掃描到資料夾', $font, [System.Drawing.Brushes]::Black, 20, 35)
$bmp.Save($fontCheck, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose(); $font.Dispose()
$light = (Get-FileHash -LiteralPath (Join-Path $out '08-receive-light.png') -Algorithm SHA256).Hash
$dark = (Get-FileHash -LiteralPath (Join-Path $out '06-receive-new.png') -Algorithm SHA256).Hash
if ($light -eq $dark) { throw 'light and dark receive screenshots are identical' }
$preview = Join-Path $out '03-preview.png'
if (-not (Test-Path -LiteralPath $preview)) { throw 'missing preview screenshot' }
Write-Host 'SCREENSHOTS_OK'
