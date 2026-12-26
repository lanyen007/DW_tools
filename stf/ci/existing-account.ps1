$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF existing account'
$data = Join-Path $root 'data'
$folder = 'C:\SCAN'
$user = 'scanner'
$password = 'KeepScan#2026'
New-Item -ItemType Directory -Path $data -Force | Out-Null

function Invoke-StF([string]$Arguments) {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.Arguments = $Arguments
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.Environment['STF_DATA_DIR'] = $data
  $psi.Environment['STF_SCAN_FOLDER'] = $folder
  $psi.Environment['STF_SMB_SHARE'] = 'SCAN'
  $psi.Environment['STF_SMB_USER'] = $user
  $psi.Environment['STF_SMB_PASSWORD'] = $password
  $p = [System.Diagnostics.Process]::Start($psi)
  if (-not $p.WaitForExit(30000)) {
    $p.Kill()
    throw "StF $Arguments timed out"
  }
  $text = $p.StandardOutput.ReadToEnd() + $p.StandardError.ReadToEnd()
  return @{ Code = $p.ExitCode; Text = $text }
}

cmd /c "net share SCAN /delete /y" | Out-Null
cmd /c "net user $user /delete" | Out-Null
$created = cmd /c "net user $user $password /add"
if ($LASTEXITCODE -ne 0) { throw "could not create the pre-existing account`n$created" }
if (Get-SmbShare -Name 'SCAN' -ErrorAction SilentlyContinue) { throw 'SCAN share already existed' }

try {
  $wrongPsi = New-Object System.Diagnostics.ProcessStartInfo
  $wrongPsi.FileName = $exe
  $wrongPsi.Arguments = '--smb-existing'
  $wrongPsi.UseShellExecute = $false
  $wrongPsi.RedirectStandardOutput = $true
  $wrongPsi.RedirectStandardError = $true
  $wrongPsi.Environment['STF_DATA_DIR'] = $data
  $wrongPsi.Environment['STF_SCAN_FOLDER'] = $folder
  $wrongPsi.Environment['STF_SMB_SHARE'] = 'SCAN'
  $wrongPsi.Environment['STF_SMB_USER'] = $user
  $wrongPsi.Environment['STF_SMB_PASSWORD'] = 'WrongPass#2026'
  $wrongProc = [System.Diagnostics.Process]::Start($wrongPsi)
  if (-not $wrongProc.WaitForExit(30000)) { $wrongProc.Kill(); throw 'wrong-password check timed out' }
  $wrongText = $wrongProc.StandardOutput.ReadToEnd() + $wrongProc.StandardError.ReadToEnd()
  Write-Host $wrongText
  if ($wrongProc.ExitCode -eq 0) { throw 'wrong password was accepted' }
  if ($wrongText -notlike '*密碼不正確*') { throw "wrong password message was unclear`n$wrongText" }
  if (Get-SmbShare -Name 'SCAN' -ErrorAction SilentlyContinue) { throw 'wrong password still created the share' }
  Write-Host 'EXISTING_WRONG_PASSWORD_OK'

  $setup = Invoke-StF '--smb-existing'
  Write-Host $setup.Text
  if ($setup.Text -notlike '*SMB_EXISTING_OK*') { throw "existing-account share setup failed`n$($setup.Text)" }
  if (-not (Test-Path -LiteralPath $folder)) { throw 'C:\SCAN was not created' }
  $share = Get-SmbShare -Name 'SCAN' -ErrorAction Stop
  if ($share.Path -ne $folder) { throw "share path was $($share.Path)" }
  $state = Get-Content -LiteralPath (Join-Path $data 'smb-state.json') -Raw | ConvertFrom-Json
  if ($state.created_user) { throw 'state claimed StF created the existing account' }
  if (-not $state.created_share) { throw 'state did not record the new share' }
  if (-not $state.granted_acl) { throw 'state did not record the folder permission' }
  if ($state.reused) { throw 'state marked a new share as reused' }
  $unc = '\\localhost\SCAN'
  cmd /c "net use $unc /delete /y" | Out-Null
  $mapped = cmd /c "net use $unc /user:$user $password"
  if ($LASTEXITCODE -ne 0) { throw "existing account could not open the share`n$mapped" }
  Set-Content -LiteralPath (Join-Path $unc 'existing-write.txt') -Value 'ok' -Encoding ASCII
  if (-not (Test-Path -LiteralPath (Join-Path $folder 'existing-write.txt'))) { throw 'existing account could not write through SMB' }
  cmd /c "net use $unc /delete /y" | Out-Null
  Write-Host 'EXISTING_SHARE_OK'

  $undo = Invoke-StF '--smb-undo'
  Write-Host $undo.Text
  if ($undo.Text -notlike '*SMB_UNDO_OK*') { throw "undo failed`n$($undo.Text)" }
  if (Get-SmbShare -Name 'SCAN' -ErrorAction SilentlyContinue) { throw 'share remained after undo' }
  $still = cmd /c "net user $user"
  if ($LASTEXITCODE -ne 0) { throw "undo deleted the pre-existing account`n$still" }
  cmd /c "net use \\127.0.0.1\IPC$ /delete /y" | Out-Null
  $logon = cmd /c "net use \\127.0.0.1\IPC$ /user:$user $password"
  if ($LASTEXITCODE -ne 0) { throw "existing account password stopped working after undo`n$logon" }
  cmd /c "net use \\127.0.0.1\IPC$ /delete /y" | Out-Null
  Write-Host 'EXISTING_ACCOUNT_KEPT_OK'
}
finally {
  cmd /c "net use \\localhost\SCAN /delete /y" | Out-Null
  cmd /c "net use \\127.0.0.1\IPC$ /delete /y" | Out-Null
  cmd /c "net share SCAN /delete /y" | Out-Null
  cmd /c "net user $user /delete" | Out-Null
}
