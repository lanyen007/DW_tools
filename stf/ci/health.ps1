$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF 連線檢查'
$scans = Join-Path $root 'scans'
$data = Join-Path $root 'data'
New-Item -ItemType Directory -Path $scans, $data -Force | Out-Null
$stop = Join-Path $root 'stop.flag'
$checkNow = Join-Path $root 'check-now.flag'
$drop = Join-Path $root 'drop-sftp.flag'
$notify = Join-Path $data 'notify.log'
$checks = Join-Path $data 'health-checks.log'
foreach ($p in @($stop, $checkNow, $drop, $notify, $checks)) {
  if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Force }
}

$env:STF_DATA_DIR = $data
$env:STF_SCAN_FOLDER = $scans
$env:STF_ENABLE_SFTP = '1'
$env:STF_SFTP_PORT = '2224'
$env:STF_USER = 'office.scan'
$env:STF_PASSWORD = 'OfficeScan#2026Long'
$env:STF_COPIER_NAME = '測試影印機'
$env:STF_COPIER_IP = '127.0.0.1'
$env:STF_COPIER_PORTS = '18080'
$env:STF_START_WAIT_MS = '1500'
$env:STF_NOTIFY_LOG = $notify
$env:STF_CHECK_LOG = $checks
$env:STF_STOP_FILE = $stop
$env:STF_CHECK_NOW_FILE = $checkNow
$env:STF_DROP_SFTP_FILE = $drop
Remove-Item Env:STF_INTERVAL_CHECK -ErrorAction SilentlyContinue

& $exe --write-test-config | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'could not write health config' }

$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 18080)
$listener.Start()

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $exe
$psi.Arguments = '--health-watch'
$psi.UseShellExecute = $false
$psi.RedirectStandardError = $true
foreach ($key in @(
  'STF_DATA_DIR','STF_SCAN_FOLDER','STF_ENABLE_SFTP','STF_SFTP_PORT','STF_USER','STF_PASSWORD',
  'STF_COPIER_NAME','STF_COPIER_IP','STF_COPIER_PORTS','STF_START_WAIT_MS','STF_NOTIFY_LOG',
  'STF_CHECK_LOG','STF_STOP_FILE','STF_CHECK_NOW_FILE','STF_DROP_SFTP_FILE'
)) {
  $psi.Environment[$key] = [string](Get-Item "Env:$key").Value
}
$proc = [System.Diagnostics.Process]::Start($psi)

function Wait-Port([int]$Port, [int]$Seconds) {
  $deadline = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $deadline) {
    try {
      $c = New-Object System.Net.Sockets.TcpClient
      $c.Connect('127.0.0.1', $Port)
      $c.Close()
      return
    } catch { Start-Sleep -Milliseconds 200 }
  }
  throw "port $Port did not open"
}

function Check-Lines {
  if (-not (Test-Path -LiteralPath $checks)) { return @() }
  return @(Get-Content -LiteralPath $checks | Where-Object { $_ -match 'reason=' })
}

function Notify-Lines {
  if (-not (Test-Path -LiteralPath $notify)) { return @() }
  return @(Get-Content -LiteralPath $notify | Where-Object { $_.Trim() -ne '' })
}

try {
  Wait-Port 2224 20
  $deadline = (Get-Date).AddSeconds(20)
  while ((Check-Lines).Count -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  $lines = @(Check-Lines)
  if ($lines.Count -lt 1 -or $lines[0] -notlike '*reason=startup*') { throw "startup check missing: $($lines -join ' | ')" }
  Write-Host 'STARTUP_CHECK_OK'

  # Default config must not run interval checks.
  Start-Sleep -Seconds 8
  $afterWait = Check-Lines
  if (@($afterWait | Where-Object { $_ -like '*reason=interval*' }).Count -ne 0) {
    throw 'interval checks ran even though the option is off'
  }
  if ($afterWait.Count -ne 1) { throw "unexpected checks while idle: $($afterWait -join ' | ')" }
  Write-Host 'NO_INTERVAL_OK'

  # A burst of address changes must become exactly one check.
  # Do not add addresses to the runner's primary adapter. A static address there can drop DHCP and disconnect the job.
  $before = (Check-Lines).Count
  $addStarted = Get-Date
  $addedIp = $false
  # Some runners briefly lack the virtual adapter that can take a temporary address.
  # Retry, and never add an address to the default-route adapter.
  for ($attempt = 1; $attempt -le 6 -and -not $addedIp; $attempt++) {
    $defaultIndex = (Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue | Sort-Object RouteMetric | Select-Object -First 1).InterfaceIndex
    Write-Host "DEFAULT_ROUTE_IF $defaultIndex attempt $attempt"
    Get-NetAdapter -IncludeHidden | ForEach-Object { Write-Host "ADAPTER $($_.ifIndex) $($_.Status) $($_.InterfaceDescription)" }
    $candidates = @(Get-NetAdapter | Where-Object {
      $_.Status -eq 'Up' -and $_.ifIndex -ne $defaultIndex -and $_.InterfaceDescription -notlike '*Loopback*'
    })
    foreach ($adapter in $candidates) {
      if ($adapter.ifIndex -eq $defaultIndex) { continue }
      try {
        New-NetIPAddress -InterfaceIndex $adapter.ifIndex -IPAddress '10.255.254.21' -PrefixLength 32 -PolicyStore ActiveStore -ErrorAction Stop | Out-Null
        New-NetIPAddress -InterfaceIndex $adapter.ifIndex -IPAddress '10.255.254.22' -PrefixLength 32 -PolicyStore ActiveStore -ErrorAction Stop | Out-Null
        Write-Host "TEST_ADAPTER $($adapter.Name)"
        $addedIp = $true
        break
      } catch {
        Write-Host "address change skipped on $($adapter.Name): $($_.Exception.Message)"
        Remove-NetIPAddress -IPAddress '10.255.254.21' -Confirm:$false -ErrorAction SilentlyContinue
      }
    }
    if (-not $addedIp) { Start-Sleep -Seconds 2 }
  }
  if (-not $addedIp) {
    # Get-NetAdapter does not list the loopback pseudo-interface. Use the IP interface instead.
    $loop = Get-NetIPInterface -AddressFamily IPv4 | Where-Object { $_.InterfaceAlias -like '*Loopback*' } | Select-Object -First 1
    if ($null -eq $loop) { throw 'could not add a temporary address on a non-primary adapter' }
    try {
      New-NetIPAddress -InterfaceIndex $loop.ifIndex -IPAddress '10.255.254.21' -PrefixLength 32 -PolicyStore ActiveStore -ErrorAction Stop | Out-Null
      New-NetIPAddress -InterfaceIndex $loop.ifIndex -IPAddress '10.255.254.22' -PrefixLength 32 -PolicyStore ActiveStore -ErrorAction Stop | Out-Null
    } catch {
      throw "loopback address change failed: $($_.Exception.Message)"
    }
    Write-Host "TEST_ADAPTER $($loop.InterfaceAlias)"
    $addedIp = $true
  }
  Write-Host ("TEST_ADDRESS_ADDED ms=" + [int]((Get-Date) - $addStarted).TotalMilliseconds)
  $deadline = (Get-Date).AddSeconds(15)
  do {
    Start-Sleep -Milliseconds 300
    $now = Check-Lines
  } while ($now.Count -le $before -and (Get-Date) -lt $deadline)
  Start-Sleep -Seconds 8
  $now = Check-Lines
  $added = $now.Count - $before
  if ($added -ne 1) { throw "network change produced $added checks, expected 1: $($now -join ' | ')" }
  if ($now[-1] -notlike '*reason=network*') { throw "network check reason was wrong: $($now[-1])" }
  Write-Host 'NETWORK_CHANGE_OK'
  Remove-NetIPAddress -IPAddress '10.255.254.21' -Confirm:$false -ErrorAction SilentlyContinue
  Remove-NetIPAddress -IPAddress '10.255.254.22' -Confirm:$false -ErrorAction SilentlyContinue

  # Stop the fake copier, ask for one check, then bring it back.
  $listener.Stop()
  Set-Content -LiteralPath $checkNow -Value 'now' -Encoding ASCII
  $deadline = (Get-Date).AddSeconds(15)
  while ((Get-Date) -lt $deadline) {
    $offline = @(Notify-Lines | Where-Object { $_ -like '*連線中斷*' -or $_ -like '*離線*' })
    if ($offline.Count -ge 1) { break }
    Start-Sleep -Milliseconds 200
  }
  $offline = @(Notify-Lines | Where-Object { $_ -like '*連線中斷*' })
  if ($offline.Count -ne 1) { throw "expected one offline notification, got $($offline.Count): $((Notify-Lines) -join ' | ')" }

  $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 18080)
  $listener.Start()
  Set-Content -LiteralPath $checkNow -Value 'now' -Encoding ASCII
  $deadline = (Get-Date).AddSeconds(15)
  while ((Get-Date) -lt $deadline) {
    $back = @(Notify-Lines | Where-Object { $_ -like '*連線已恢復*' })
    if ($back.Count -ge 1) { break }
    Start-Sleep -Milliseconds 200
  }
  $back = @(Notify-Lines | Where-Object { $_ -like '*連線已恢復*' })
  if ($back.Count -ne 1) { throw "expected one recovery notification, got $($back.Count): $((Notify-Lines) -join ' | ')" }
  Write-Host 'COPIER_NOTIFY_OK'

  Set-Content -LiteralPath $drop -Value 'drop' -Encoding ASCII
  Start-Sleep -Seconds 1
  Wait-Port 2224 15
  Write-Host 'SERVER_RESTART_OK'
}
finally {
  try { $listener.Stop() } catch {}
  Set-Content -LiteralPath $stop -Value 'stop' -Encoding ASCII
  if (-not $proc.WaitForExit(8000)) { $proc.Kill() }
  Remove-NetIPAddress -IPAddress '10.255.254.21' -Confirm:$false -ErrorAction SilentlyContinue
  Remove-NetIPAddress -IPAddress '10.255.254.22' -Confirm:$false -ErrorAction SilentlyContinue
}

Write-Host 'HEALTH_OK'
