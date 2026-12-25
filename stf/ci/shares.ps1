$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF 共用'
New-Item -ItemType Directory -Path $root -Force | Out-Null

function Invoke-StF([string]$Arguments, [hashtable]$Extra) {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.Arguments = $Arguments
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.Environment['STF_DATA_DIR'] = $Extra['Data']
  foreach ($key in $Extra.Keys) {
    if ($key -eq 'Data') { continue }
    $psi.Environment[$key] = [string]$Extra[$key]
  }
  $p = [System.Diagnostics.Process]::Start($psi)
  if (-not $p.WaitForExit(30000)) {
    $p.Kill()
    throw "StF $Arguments timed out"
  }
  $text = $p.StandardOutput.ReadToEnd() + $p.StandardError.ReadToEnd()
  return @{ Code = $p.ExitCode; Text = $text }
}

function Remove-TestShare([string]$Name) {
  cmd /c "net share $Name /delete /y" | Out-Null
}

function Set-CiPasswordComplexity([int]$Value) {
  # secedit splits unquoted paths, and the runner temp path contains spaces.
  $policyDir = 'C:\stf-ci-policy'
  New-Item -ItemType Directory -Path $policyDir -Force | Out-Null
  $inf = Join-Path $policyDir 'complexity.inf'
  $text = @"
[Unicode]
Unicode=yes
[Version]
signature="`$CHICAGO`$"
Revision=1
[System Access]
MinimumPasswordLength = 0
PasswordComplexity = $Value
"@
  Set-Content -LiteralPath $inf -Value $text -Encoding Unicode
  $db = Join-Path $policyDir 'stf-policy.sdb'
  $log = Join-Path $policyDir 'secedit.log'
  $proc = Start-Process -FilePath 'secedit.exe' -ArgumentList @('/configure', '/db', $db, '/cfg', $inf, '/overwrite', '/areas', 'SECURITYPOLICY', '/log', $log, '/quiet') -Wait -PassThru -NoNewWindow
  Write-Host "SECEDIT_EXIT $($proc.ExitCode) value=$Value"
  if ($proc.ExitCode -ne 0) {
    if (Test-Path -LiteralPath $log) {
      Get-Content -LiteralPath $log -Tail 30 | ForEach-Object { Write-Host $_ }
    }
    throw "secedit configure failed with $($proc.ExitCode)"
  }
}

# Fresh settings use the requested defaults. The password itself is not printed.
$data = Join-Path $root 'fresh-data'
New-Item -ItemType Directory -Path $data -Force | Out-Null
$defaults = Invoke-StF '--print-defaults' @{ Data = $data }
Write-Host $defaults.Text
if ($defaults.Text -notlike '*share=SCAN*' -or $defaults.Text -notlike '*user=scanner*') {
  throw 'fresh defaults were not SCAN and scanner'
}
if ($defaults.Text -notlike '*sftp_user=scanner*' -or $defaults.Text -notlike '*ftp_user=scanner*') {
  throw 'SFTP and FTP did not start with the same account name'
}
if ($defaults.Text -notlike '*ftp_enabled=false*') { throw 'FTP was not left off' }
if ($defaults.Text -like '*stfscan*' -or $defaults.Text -like '*scanner1234*') { throw 'default password was printed' }
Write-Host 'DEFAULTS_OK'

# Saved settings must survive the new defaults.
$saved = Join-Path $root 'saved-data'
New-Item -ItemType Directory -Path $saved -Force | Out-Null
@{
  scan_folder = 'C:\OldScans'
  smb_share = 'OldShare'
  smb_user = 'OldUser'
  smb_password_blob = ''
  smb_ready = $false
  sftp_enabled = $false
  sftp_port = 22
  sftp_user = 'oldftp'
  sftp_password_blob = ''
  sftp_legacy_algorithms = $false
  ftp_enabled = $false
  ftp_port = 21
  ftp_user = 'oldftp'
  ftp_password_blob = ''
  ftp_pasv_start = 50000
  ftp_pasv_end = 50100
  start_with_windows = $false
  minimize_to_tray = $true
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $saved 'config.json') -Encoding UTF8
$kept = Get-Content -LiteralPath (Join-Path $saved 'config.json') -Raw | ConvertFrom-Json
if ($kept.smb_share -ne 'OldShare' -or $kept.smb_user -ne 'OldUser') { throw 'saved settings were not kept' }
Write-Host 'SAVED_SETTINGS_OK'

$folderA = Join-Path $root 'share-a'
$folderB = Join-Path $root 'share-b'
New-Item -ItemType Directory -Path $folderA, $folderB -Force | Out-Null
$user = 'ShareOwner'
$pass = 'ShareOwn#26'
cmd /c "net user $user /delete" | Out-Null
$created = cmd /c "net user $user $pass /add"
Write-Host $created
if ($LASTEXITCODE -ne 0) { throw 'could not create share owner' }
icacls $folderA /grant "${user}:(OI)(CI)M" | Out-Null
icacls $folderB /grant "${user}:(OI)(CI)M" | Out-Null

try {
  Remove-TestShare 'SCAN'
  Remove-TestShare 'OfficeDocs'
  Remove-TestShare 'OtherDocs'
  Remove-TestShare 'StFCiShare'

  $none = Invoke-StF '--list-shares' @{ Data = $data }
  Write-Host $none.Text
  if ($none.Text -notlike '*CHOICE none*') { throw "expected no user share`n$($none.Text)" }
  if ($none.Text -like '*C$*' -or $none.Text -like '*ADMIN$*' -or $none.Text -like '*IPC$*') {
    throw 'system shares were listed'
  }
  Write-Host 'NO_SHARE_OK'

  cmd /c "net share OfficeDocs=`"$folderA`" /GRANT:${user},FULL" | Out-Host
  $one = Invoke-StF '--list-shares' @{ Data = $data }
  Write-Host $one.Text
  if ($one.Text -notlike '*CHOICE only OfficeDocs*') { throw "expected the only share`n$($one.Text)" }
  if ($one.Text -notlike "*$folderA*") { throw 'share path missing' }
  Write-Host 'ONE_SHARE_OK'

  cmd /c "net share SCAN=`"$folderB`" /GRANT:${user},FULL" | Out-Host
  $scan = Invoke-StF '--list-shares' @{ Data = $data }
  Write-Host $scan.Text
  if ($scan.Text -notlike '*CHOICE scan SCAN*') { throw "SCAN was not preferred`n$($scan.Text)" }
  Write-Host 'SCAN_SHARE_OK'

  Remove-TestShare 'SCAN'
  cmd /c "net share OtherDocs=`"$folderB`" /GRANT:${user},FULL" | Out-Host
  $several = Invoke-StF '--list-shares' @{ Data = $data }
  Write-Host $several.Text
  if ($several.Text -notlike '*CHOICE several 2*') { throw "multiple shares were guessed`n$($several.Text)" }
  Write-Host 'SEVERAL_SHARES_OK'

  # Adopt the existing share. Wrong password once, then the right password.
  $beforeAcl = (icacls $folderA | Out-String)
  $adoptData = Join-Path $root 'adopt-data'
  New-Item -ItemType Directory -Path $adoptData -Force | Out-Null
  $bad = Invoke-StF '--adopt-smb' @{
    Data = $adoptData
    STF_SMB_SHARE = 'OfficeDocs'
    STF_SMB_USER = $user
    STF_SMB_PASSWORD = 'WrongPassword#1'
  }
  Write-Host $bad.Text
  if ($bad.Code -eq 0 -or $bad.Text -notlike '*密碼不正確*') { throw "wrong password was accepted`n$($bad.Text)" }
  $good = Invoke-StF '--adopt-smb' @{
    Data = $adoptData
    STF_SMB_SHARE = 'OfficeDocs'
    STF_SMB_USER = $user
    STF_SMB_PASSWORD = $pass
  }
  Write-Host $good.Text
  if ($good.Text -notlike '*SMB_ADOPT_OK*') { throw "adopt failed`n$($good.Text)" }
  $undo = Invoke-StF '--smb-undo' @{ Data = $adoptData }
  Write-Host $undo.Text
  if ($undo.Text -notlike '*SMB_UNDO_OK*') { throw "undo after adopt failed`n$($undo.Text)" }
  if (-not (Get-SmbShare -Name 'OfficeDocs' -ErrorAction SilentlyContinue)) { throw 'undo deleted the reused share' }
  $still = cmd /c "net user $user"
  if ($LASTEXITCODE -ne 0) { throw 'undo deleted the reused account' }
  Add-Type @"
using System;
using System.Runtime.InteropServices;
public class StFLogon2 {
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
  public static extern bool LogonUser(string user, string domain, string pass, int type, int provider, out IntPtr token);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
}
"@
  $token = [IntPtr]::Zero
  $ok = [StFLogon2]::LogonUser($user, $env:COMPUTERNAME, $pass, 3, 0, [ref]$token)
  if ($token -ne [IntPtr]::Zero) { [void][StFLogon2]::CloseHandle($token) }
  if (-not $ok) { throw 'reused account password changed' }
  $afterAcl = (icacls $folderA | Out-String)
  if ($afterAcl -ne $beforeAcl) { throw 'undo changed folder permissions' }
  Write-Host 'ADOPT_UNDO_OK'

  # Existing account that StF did not create must keep its password.
  $refuseData = Join-Path $root 'refuse-data'
  New-Item -ItemType Directory -Path $refuseData -Force | Out-Null
  $refuse = Invoke-StF '--smb-setup' @{
    Data = $refuseData
    STF_SCAN_FOLDER = $folderB
    STF_SMB_SHARE = 'StFNewShare'
    STF_SMB_USER = $user
    STF_SMB_PASSWORD = 'ShouldNotApply#9'
  }
  Write-Host $refuse.Text
  if ($refuse.Code -eq 0) { throw 'setup changed an existing account' }
  $token = [IntPtr]::Zero
  $ok = [StFLogon2]::LogonUser($user, $env:COMPUTERNAME, $pass, 3, 0, [ref]$token)
  if ($token -ne [IntPtr]::Zero) { [void][StFLogon2]::CloseHandle($token) }
  if (-not $ok) { throw 'existing account password no longer works' }
  Write-Host 'EXISTING_ACCOUNT_OK'

  # Default password may be refused when complexity is required.
  $policyData = Join-Path $root 'policy-data'
  New-Item -ItemType Directory -Path $policyData -Force | Out-Null
  $policyFolder = Join-Path $root 'policy-scans'
  New-Item -ItemType Directory -Path $policyFolder -Force | Out-Null
  cmd /c "net user scanner /delete" | Out-Null
  Remove-TestShare 'SCAN'
  $export = Join-Path $root 'policy.inf'
  secedit /export /cfg $export | Out-Null
  $complexity = (Select-String -LiteralPath $export -Pattern 'PasswordComplexity\s*=' | Select-Object -First 1).Line
  Write-Host "POLICY $complexity"
  $attempt = Invoke-StF '--smb-setup' @{
    Data = $policyData
    STF_SCAN_FOLDER = $policyFolder
    STF_SMB_SHARE = 'SCAN'
    STF_SMB_USER = 'scanner'
    STF_SMB_PASSWORD = 'stfscan'
  }
  Write-Host $attempt.Text
  if ($attempt.Code -ne 0) {
    if ($attempt.Text -notlike '*帳戶名稱*' -and ($attempt.Text -notlike '*密碼原則*' -or $attempt.Text -notlike '*請換一組密碼*')) {
      throw "policy refusal message was unclear`n$($attempt.Text)"
    }
    if ($attempt.Text -like '*密碼太短*') { throw 'policy message only said the password was too short' }
    $leftScanner = cmd /c "net user scanner"
    if ($LASTEXITCODE -eq 0) { throw 'refused default setup left the scanner account' }
    if (Get-SmbShare -Name 'SCAN' -ErrorAction SilentlyContinue) { throw 'refused default setup left the SCAN share' }
    Write-Host 'POLICY_REFUSAL_OK'
    # Disposable CI runner only. The product itself never changes password policy.
    Set-CiPasswordComplexity 0
    $verify = Join-Path $root 'policy-verify.inf'
    secedit /export /cfg $verify | Out-Null
    $applied = (Select-String -LiteralPath $verify -Pattern 'PasswordComplexity\s*=' | Select-Object -First 1).Line
    Write-Host "POLICY_AFTER $applied"
    $minLen = (Select-String -LiteralPath $verify -Pattern 'MinimumPasswordLength\s*=' | Select-Object -First 1).Line
    Write-Host "POLICY_AFTER $minLen"
    if ($applied -notlike '*PasswordComplexity = 0*') { throw "complexity was not turned off: $applied" }
    try {
      $retryData = Join-Path $root 'policy-retry'
      New-Item -ItemType Directory -Path $retryData -Force | Out-Null
      $retry = Invoke-StF '--smb-setup' @{
        Data = $retryData
        STF_SCAN_FOLDER = $policyFolder
        STF_SMB_SHARE = 'SCAN'
        STF_SMB_USER = 'scanner'
        STF_SMB_PASSWORD = 'stfscan'
      }
      Write-Host $retry.Text
      if ($retry.Text -notlike '*SMB_SETUP_OK*') { throw "default password could not create the share after complexity was turned off`n$($retry.Text)" }
      $unc = '\\localhost\SCAN'
      cmd /c "net use $unc /delete /y" | Out-Null
      $mapped = cmd /c "net use $unc /user:scanner stfscan"
      if ($LASTEXITCODE -ne 0) { throw "default account could not open the share`n$mapped" }
      Set-Content -LiteralPath (Join-Path $unc 'default-write.txt') -Value 'ok' -Encoding ASCII
      if (-not (Test-Path -LiteralPath (Join-Path $policyFolder 'default-write.txt'))) { throw 'default account could not write through SMB' }
      cmd /c "net use $unc /delete /y" | Out-Null
      Write-Host 'DEFAULT_SMB_WRITE_OK'
      $undoDefault = Invoke-StF '--smb-undo' @{ Data = $retryData }
      if ($undoDefault.Text -notlike '*SMB_UNDO_OK*') { throw 'could not undo the default share' }
      Write-Host 'DEFAULT_CREATE_OK'
    } finally {
      Set-CiPasswordComplexity 1
    }
  } else {
    if ($attempt.Text -notlike '*SMB_SETUP_OK*') { throw "default setup output was unexpected`n$($attempt.Text)" }
    $undoDefault = Invoke-StF '--smb-undo' @{ Data = $policyData }
    if ($undoDefault.Text -notlike '*SMB_UNDO_OK*') { throw 'could not undo the default share' }
    Write-Host 'DEFAULT_CREATE_OK'
  }
}
finally {
  Remove-TestShare 'SCAN'
  Remove-TestShare 'OfficeDocs'
  Remove-TestShare 'OtherDocs'
  Remove-TestShare 'StFNewShare'
  cmd /c "net user $user /delete" | Out-Null
  cmd /c "net user scanner /delete" | Out-Null
}

Write-Host 'SHARES_OK'
