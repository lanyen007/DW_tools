$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF 生命週期'
$scans = Join-Path $root 'scans'
$data = Join-Path $root 'data'
New-Item -ItemType Directory -Path $scans, $data -Force | Out-Null
$env:STF_DATA_DIR = $data
$env:STF_SCAN_FOLDER = $scans
$log = Join-Path $data 'lifecycle.txt'
$script:MainHwnd = [IntPtr]::Zero

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class StFWin {
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hWnd, StringBuilder name, int max);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
  public struct POINT { public int X; public int Y; }
}
"@

function Write-Life([string]$msg) {
  $line = "$(Get-Date -Format o) $msg"
  Add-Content -LiteralPath $log -Value $line -Encoding UTF8
  Write-Host $line
}

function Start-Gui([string]$Page, [string]$Arguments = '') {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.Arguments = $Arguments
  $psi.UseShellExecute = $false
  $psi.RedirectStandardError = $true
  $psi.Environment['STF_DATA_DIR'] = $data
  $psi.Environment['STF_SCAN_FOLDER'] = $scans
  $psi.Environment['STF_UI_PAGE'] = $Page
  $psi.Environment['STF_START_WAIT_MS'] = '1000'
  $psi.Environment['STF_CI_TRAY_EVENTS'] = '1'
  return [System.Diagnostics.Process]::Start($psi)
}

function Find-StFWindow([int]$ProcessId) {
  $found = [IntPtr]::Zero
  $callback = [StFWin+EnumProc]{
    param([IntPtr]$hWnd, [IntPtr]$lParam)
    $windowPid = 0
    [void][StFWin]::GetWindowThreadProcessId($hWnd, [ref]$windowPid)
    if ($windowPid -ne $ProcessId) { return $true }
    $title = New-Object System.Text.StringBuilder 256
    [void][StFWin]::GetWindowText($hWnd, $title, $title.Capacity)
    if ($title.ToString() -ne 'StF 掃描到資料夾') { return $true }
    $class = New-Object System.Text.StringBuilder 64
    [void][StFWin]::GetClassName($hWnd, $class, $class.Capacity)
    if ($class.ToString() -eq '#32770') { return $true }
    $rect = New-Object StFWin+RECT
    [void][StFWin]::GetWindowRect($hWnd, [ref]$rect)
    if (($rect.Right - $rect.Left) -lt 400 -or ($rect.Bottom - $rect.Top) -lt 300) { return $true }
    $script:FoundHwnd = $hWnd
    return $false
  }
  $script:FoundHwnd = [IntPtr]::Zero
  [void][StFWin]::EnumWindows($callback, [IntPtr]::Zero)
  return $script:FoundHwnd
}

function Wait-Window($proc, [int]$Seconds) {
  $deadline = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $deadline) {
    $proc.Refresh()
    if ($proc.HasExited) { return $false }
    $ready = Join-Path $data 'gui-ready.txt'
    if (Test-Path -LiteralPath $ready) {
      $hwnd = Find-StFWindow $proc.Id
      if ($hwnd -ne [IntPtr]::Zero) {
        $script:MainHwnd = $hwnd
        return $true
      }
    }
    Start-Sleep -Milliseconds 250
  }
  return $false
}

function Read-Frame {
  $path = Join-Path $data 'gui-frame.txt'
  for ($attempt = 0; $attempt -lt 8; $attempt++) {
    if (-not (Test-Path -LiteralPath $path)) { Start-Sleep -Milliseconds 50; continue }
    $text = Get-Content -LiteralPath $path -Raw -ErrorAction SilentlyContinue
    if ($null -ne $text -and $text.Trim() -match '^\d+$') { return [int]$text.Trim() }
    Start-Sleep -Milliseconds 50
  }
  return 0
}

function Hide-Main([int]$Seconds) {
  if ($script:MainHwnd -eq [IntPtr]::Zero -or -not [StFWin]::IsWindow($script:MainHwnd)) {
    throw 'remembered StF window handle is gone'
  }
  [void][StFWin]::PostMessage($script:MainHwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
  $deadline = (Get-Date).AddSeconds(8)
  while ((Get-Date) -lt $deadline -and [StFWin]::IsWindowVisible($script:MainHwnd)) {
    Start-Sleep -Milliseconds 200
  }
  if ([StFWin]::IsWindowVisible($script:MainHwnd)) { throw 'window stayed visible after close' }
  Start-Sleep -Seconds $Seconds
  if ([StFWin]::IsWindowVisible($script:MainHwnd)) { throw 'hidden window became visible by itself' }
}

function Assert-Restored([string]$Why) {
  $before = Read-Frame
  $deadline = (Get-Date).AddSeconds(8)
  while ((Get-Date) -lt $deadline) {
    if ([StFWin]::IsWindow($script:MainHwnd) -and [StFWin]::IsWindowVisible($script:MainHwnd)) { break }
    Start-Sleep -Milliseconds 200
  }
  if (-not [StFWin]::IsWindowVisible($script:MainHwnd)) { throw "window was not visible after $Why" }
  $rect = New-Object StFWin+RECT
  [void][StFWin]::GetWindowRect($script:MainHwnd, [ref]$rect)
  if (($rect.Right - $rect.Left) -lt 400 -or ($rect.Bottom - $rect.Top) -lt 300) {
    throw "restored window is too small after $Why"
  }
  $frameDeadline = (Get-Date).AddSeconds(6)
  while ((Get-Date) -lt $frameDeadline -and (Read-Frame) -le $before) { Start-Sleep -Milliseconds 200 }
  if ((Read-Frame) -le $before) { throw "window did not redraw after $Why" }
  Click-ReceiveTab
  $pageDeadline = (Get-Date).AddSeconds(6)
  $page = ''
  while ((Get-Date) -lt $pageDeadline) {
    $pagePath = Join-Path $data 'gui-page.txt'
    if (Test-Path -LiteralPath $pagePath) { $page = (Get-Content -LiteralPath $pagePath -Raw).Trim() }
    if ($page -eq 'receive') { break }
    Start-Sleep -Milliseconds 200
  }
  if ($page -ne 'receive') { throw "button did not respond after ${Why}: page=$page" }
  Write-Life "RESTORED $Why"
}

function Click-ReceiveTab {
  [void][StFWin]::SetForegroundWindow($script:MainHwnd)
  $client = New-Object StFWin+RECT
  [void][StFWin]::GetClientRect($script:MainHwnd, [ref]$client)
  $origin = New-Object StFWin+POINT
  $origin.X = 0
  $origin.Y = 0
  [void][StFWin]::ClientToScreen($script:MainHwnd, [ref]$origin)
  foreach ($x in @(210, 250, 290, 330)) {
    $pagePath = Join-Path $data 'gui-page.txt'
    if ((Test-Path -LiteralPath $pagePath) -and ((Get-Content -LiteralPath $pagePath -Raw).Trim() -eq 'receive')) { return }
    [void][StFWin]::SetCursorPos($origin.X + $x, $origin.Y + 28)
    [StFWin]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    [StFWin]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 250
  }
}

function Signal-Event([string]$Name) {
  $ev = [System.Threading.EventWaitHandle]::OpenExisting($Name)
  [void]$ev.Set()
  $ev.Dispose()
}

function Read-RunEntry {
  $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
  $item = Get-ItemProperty -Path $key -Name 'StF' -ErrorAction SilentlyContinue
  if ($null -eq $item) { return $null }
  return [string]$item.StF
}

$on = & $exe --autostart-on | Out-String
Write-Host $on
$entry = Read-RunEntry
if (-not $entry -or $entry -notlike '*--from-startup*') { throw "start-up entry missing: $entry" }
if ($entry -notlike "*$exe*") { throw "start-up entry does not point at this exe: $entry" }

$movedDir = Join-Path $root 'moved'
New-Item -ItemType Directory -Path $movedDir -Force | Out-Null
$movedExe = Join-Path $movedDir 'StF.exe'
Copy-Item -LiteralPath $exe -Destination $movedExe
$sync = & $movedExe --autostart-sync | Out-String
Write-Host $sync
$entry = Read-RunEntry
if ($entry -notlike "*$movedExe*") { throw "start-up entry was not corrected after the move: $entry" }

$off = & $exe --autostart-off | Out-String
Write-Host $off
if (Read-RunEntry) { throw 'start-up entry remained after turning the option off' }
Write-Host 'AUTOSTART_OK'

$first = Start-Gui 'main'
try {
  if (-not (Wait-Window $first 25)) {
    $err = $first.StandardError.ReadToEnd()
    throw "first GUI start failed exited=$($first.HasExited) code=$($first.ExitCode) err=$err"
  }
  Write-Life "FIRST_WINDOW pid=$($first.Id) hwnd=$($script:MainHwnd)"

  Hide-Main 2
  $first.Refresh()
  Write-Life "AFTER_CLOSE exited=$($first.HasExited) visible=$([StFWin]::IsWindowVisible($script:MainHwnd))"
  if ($first.HasExited) { throw 'closing the window stopped StF instead of leaving it in the tray' }

  $second = Start-Gui 'setup-ricoh'
  try {
    if (-not $second.WaitForExit(15000)) {
      $second.Kill()
      $second.WaitForExit(5000) | Out-Null
      throw 'second start did not exit'
    }
    if ($second.ExitCode -ne 0) { throw "second start exited with $($second.ExitCode)" }
    $first.Refresh()
    if ($first.HasExited) { throw 'the first copy exited when StF was started again' }
    $alive = @(Get-Process -Name 'StF' -ErrorAction SilentlyContinue)
    if ($alive.Count -ne 1) { throw "expected one StF process, found $($alive.Count)" }
    Assert-Restored 'first second-start'
    Write-Host 'SINGLE_INSTANCE_OK'

    for ($i = 1; $i -le 3; $i++) {
      Hide-Main 11
      $again = Start-Gui 'main'
      if (-not $again.WaitForExit(10000)) { $again.Kill(); throw "second start $i did not exit" }
      Assert-Restored "second start round $i"
      Hide-Main 1
      $again2 = Start-Gui 'main'
      if (-not $again2.WaitForExit(10000)) { $again2.Kill(); throw "second start repeat $i did not exit" }
      Assert-Restored "second start repeat $i"
    }
    Write-Host 'RESTORE_SECOND_START_OK'

    for ($i = 1; $i -le 3; $i++) {
      Hide-Main 11
      Signal-Event 'Local\StF-TestTray'
      Assert-Restored "tray event round $i"
      Hide-Main 1
      Signal-Event 'Local\StF-TestTray'
      Assert-Restored "tray event repeat $i"
    }
    Write-Host 'RESTORE_TRAY_EVENT_OK'

    for ($i = 1; $i -le 3; $i++) {
      Hide-Main 11
      Signal-Event 'Local\StF-TestMenuShow'
      Assert-Restored "menu show round $i"
      Hide-Main 1
      Signal-Event 'Local\StF-TestMenuShow'
      Assert-Restored "menu show repeat $i"
    }
    Write-Host 'RESTORE_MENU_EVENT_OK'

    Hide-Main 2
    # Arrival tracking only accepts scan files, not .txt.
    $hiddenFile = Join-Path $scans '隱藏時收到.jpg'
    [System.IO.File]::WriteAllBytes($hiddenFile, [byte[]](0xFF, 0xD8, 0xFF, 0xD9))
    $arrival = Join-Path $data 'hidden-arrival.txt'
    $deadline = (Get-Date).AddSeconds(8)
    while ((Get-Date) -lt $deadline -and -not (Test-Path -LiteralPath $arrival)) { Start-Sleep -Milliseconds 200 }
    if (-not (Test-Path -LiteralPath $arrival)) { throw 'hidden window did not notice a new scan file' }
    if ([StFWin]::IsWindowVisible($script:MainHwnd)) { throw 'arrival check brought the window back' }
    Write-Host 'HIDDEN_ARRIVAL_OK'

    Signal-Event 'Local\StF-TestMenuQuit'
    if (-not $first.WaitForExit(8000)) { throw 'quit while hidden did not end StF' }
    Write-Host 'HIDDEN_QUIT_OK'
    Write-Host 'TRAY_CLICK_NOT_EXERCISED real tray clicks were not sent; tray and menu restore used the same handlers through test events'
  } finally {
    if (-not $second.HasExited) { $second.Kill() }
  }

  if (-not $first.HasExited) { $first.Kill(); $first.WaitForExit(5000) | Out-Null }
  $third = Start-Gui 'setup-ricoh'
  try {
    if (-not (Wait-Window $third 25)) {
      $err = if ($third.HasExited) { $third.StandardError.ReadToEnd() } else { '' }
      throw "reopened GUI failed exited=$($third.HasExited) err=$err"
    }
    Write-Life "REOPEN pid=$($third.Id)"
  } finally {
    if (-not $third.HasExited) { $third.Kill() }
  }
} finally {
  if (-not $first.HasExited) { $first.Kill() }
}

$env:STF_ENABLE_SFTP = '1'
$env:STF_SFTP_PORT = '2223'
$env:STF_USER = 'office.scan'
$env:STF_PASSWORD = 'OfficeScan#2026Long'
& $exe --write-test-config | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'could not write startup config' }
$startup = Start-Gui 'main' '--from-startup'
try {
  $deadline = (Get-Date).AddSeconds(20)
  $opened = $false
  while ((Get-Date) -lt $deadline) {
    try {
      $c = New-Object System.Net.Sockets.TcpClient
      $c.Connect('127.0.0.1', 2223)
      $c.Close()
      $opened = $true
      break
    } catch {
      Start-Sleep -Milliseconds 250
    }
  }
  if (-not $opened) { throw 'start-up launch did not begin receiving' }
  $startup.Refresh()
  if ($startup.HasExited) { throw 'start-up launch exited' }
  $readyDeadline = (Get-Date).AddSeconds(15)
  while ((Get-Date) -lt $readyDeadline -and -not (Test-Path -LiteralPath (Join-Path $data 'gui-ready.txt'))) {
    Start-Sleep -Milliseconds 200
  }
  $hiddenHwnd = Find-StFWindow $startup.Id
  if ($hiddenHwnd -ne [IntPtr]::Zero -and [StFWin]::IsWindowVisible($hiddenHwnd)) {
    throw 'start-up launch showed a window'
  }
  Write-Host 'STARTUP_TRAY_OK'
  Start-Sleep -Seconds 11
  $startup.Refresh()
  if ($startup.HasExited) { throw 'start-up launch exited while hidden' }
  $wake = Start-Gui 'main'
  if (-not $wake.WaitForExit(10000)) { $wake.Kill(); throw 'second start did not exit after start-up hide' }
  $deadline = (Get-Date).AddSeconds(8)
  $shown = $false
  while ((Get-Date) -lt $deadline) {
    $hwnd = Find-StFWindow $startup.Id
    if ($hwnd -ne [IntPtr]::Zero -and [StFWin]::IsWindowVisible($hwnd)) {
      $script:MainHwnd = $hwnd
      $shown = $true
      break
    }
    Start-Sleep -Milliseconds 200
  }
  if (-not $shown) { throw 'start-up hidden window did not come back' }
  Write-Host 'STARTUP_RESTORE_OK'
} finally {
  if (-not $startup.HasExited) { $startup.Kill() }
}

Write-Host 'LIFECYCLE_OK'
