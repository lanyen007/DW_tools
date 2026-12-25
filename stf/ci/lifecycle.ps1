$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF 生命週期'
$scans = Join-Path $root 'scans'
$data = Join-Path $root 'data'
New-Item -ItemType Directory -Path $scans, $data -Force | Out-Null
$env:STF_DATA_DIR = $data
$env:STF_SCAN_FOLDER = $scans
$log = Join-Path $data 'lifecycle.txt'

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
  return [System.Diagnostics.Process]::Start($psi)
}

function Wait-Window($proc, [int]$Seconds) {
  $deadline = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $deadline) {
    $proc.Refresh()
    if ($proc.HasExited) { return $false }
    if ($proc.MainWindowHandle -ne 0) { return $true }
    Start-Sleep -Milliseconds 250
  }
  return $false
}

function Read-RunEntry {
  $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
  $item = Get-ItemProperty -Path $key -Name 'StF' -ErrorAction SilentlyContinue
  if ($null -eq $item) { return $null }
  return [string]$item.StF
}

# Start-up entry is created, corrected after the portable folder moves, and removed.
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
  Write-Life "FIRST_WINDOW pid=$($first.Id)"

  $null = $first.CloseMainWindow()
  Start-Sleep -Seconds 2
  $first.Refresh()
  Write-Life "AFTER_CLOSE exited=$($first.HasExited) handle=$($first.MainWindowHandle)"
  if ($first.HasExited) { throw 'closing the window stopped StF instead of leaving it in the tray' }

  $second = Start-Gui 'setup-ricoh'
  try {
    if (-not $second.WaitForExit(15000)) {
      $first.Refresh()
      $second.Kill()
      $second.WaitForExit(5000) | Out-Null
      $secondErr = $second.StandardError.ReadToEnd()
      $mark = Join-Path $data 'instance.txt'
      $seen = if (Test-Path -LiteralPath $mark) { Get-Content -LiteralPath $mark -Raw } else { 'missing' }
      throw "second start did not exit firstExited=$($first.HasExited) instance=$seen err=$secondErr"
    }
    $secondErr = $second.StandardError.ReadToEnd()
    Write-Life "SECOND_ERR $secondErr"
    Write-Life "SECOND exited=$($second.HasExited) code=$($second.ExitCode)"
    if ($second.ExitCode -ne 0) { throw "second start exited with $($second.ExitCode)" }
    $first.Refresh()
    if ($first.HasExited) { throw 'the first copy exited when StF was started again' }
    $alive = @(Get-Process -Name 'StF' -ErrorAction SilentlyContinue)
    if ($alive.Count -ne 1) { throw "expected one StF process, found $($alive.Count)" }
    if (-not (Wait-Window $first 10)) { throw 'starting StF again did not bring the existing window back' }
    Write-Host 'SINGLE_INSTANCE_OK'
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

# Start with Windows: hidden window, saved receive settings, no admin prompt.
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
  if ($startup.MainWindowHandle -ne 0) {
    Add-Type @"
using System;
using System.Runtime.InteropServices;
public class StFWin {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
}
"@
    if ([StFWin]::IsWindowVisible($startup.MainWindowHandle)) { throw 'start-up launch showed a window' }
  }
  Write-Host 'STARTUP_TRAY_OK'
} finally {
  if (-not $startup.HasExited) { $startup.Kill() }
}

Write-Host 'LIFECYCLE_OK'
