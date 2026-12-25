$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF 生命週期'
$scans = Join-Path $root 'scans'
$data = Join-Path $root 'data'
New-Item -ItemType Directory -Path $scans, $data -Force | Out-Null
$log = Join-Path $data 'lifecycle.txt'
function Write-Life([string]$msg) {
  $line = "$(Get-Date -Format o) $msg"
  Add-Content -LiteralPath $log -Value $line -Encoding UTF8
  Write-Host $line
}

function Start-Gui([string]$Page) {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.UseShellExecute = $false
  $psi.RedirectStandardError = $true
  $psi.Environment['STF_DATA_DIR'] = $data
  $psi.Environment['STF_SCAN_FOLDER'] = $scans
  $psi.Environment['STF_UI_PAGE'] = $Page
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

$first = Start-Gui 'main'
try {
  if (-not (Wait-Window $first 20)) {
    $err = $first.StandardError.ReadToEnd()
    throw "first GUI start failed exited=$($first.HasExited) code=$($first.ExitCode) err=$err"
  }
  Write-Life "FIRST_WINDOW pid=$($first.Id)"

  # Ask the window to close. With tray enabled, the process should stay alive.
  $null = $first.CloseMainWindow()
  Start-Sleep -Seconds 2
  $first.Refresh()
  Write-Life "AFTER_CLOSE exited=$($first.HasExited) code=$($first.ExitCode) handle=$($first.MainWindowHandle)"

  $second = Start-Gui 'setup-ricoh'
  try {
    $secondReady = Wait-Window $second 20
    $second.Refresh()
    Write-Life "SECOND ready=$secondReady exited=$($second.HasExited) code=$($second.ExitCode)"
    if ($second.HasExited) {
      $crash = Join-Path $data 'crash.log'
      $crashText = if (Test-Path -LiteralPath $crash) { Get-Content -LiteralPath $crash -Raw } else { '' }
      throw "second GUI start exited code=$($second.ExitCode) crash=$crashText"
    }
    if (-not $secondReady) { throw 'second GUI start did not show a window' }

    # Reopen sequence used by the earlier screenshot script: stop the first window, start another page.
    if (-not $first.HasExited) { $first.Kill(); $first.WaitForExit(5000) | Out-Null }
    if (-not $second.HasExited) { $second.Kill(); $second.WaitForExit(5000) | Out-Null }
    $third = Start-Gui 'setup-ricoh'
    try {
      $thirdReady = Wait-Window $third 20
      $third.Refresh()
      Write-Life "REOPEN ready=$thirdReady exited=$($third.HasExited) code=$($third.ExitCode)"
      if ($third.HasExited -or -not $thirdReady) {
        $crash = Join-Path $data 'crash.log'
        $crashText = if (Test-Path -LiteralPath $crash) { Get-Content -LiteralPath $crash -Raw } else { '' }
        throw "reopened GUI failed exited=$($third.HasExited) code=$($third.ExitCode) crash=$crashText"
      }
    } finally {
      if (-not $third.HasExited) { $third.Kill() }
    }
  } finally {
    if (-not $second.HasExited) { $second.Kill() }
  }
} finally {
  if (-not $first.HasExited) { $first.Kill() }
}
Write-Host 'LIFECYCLE_OK'
