$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
if (-not $exe) { throw 'STF_EXE is not set' }
$root = Join-Path $env:RUNNER_TEMP 'StF 測試資料'
$data = Join-Path $root 'data'
$scans = Join-Path $root '掃描資料夾'
New-Item -ItemType Directory -Path $data, $scans -Force | Out-Null
$env:STF_DATA_DIR = $data
$env:STF_SCAN_FOLDER = $scans
$env:STF_USER = 'office.scan'
$env:STF_PASSWORD = 'OfficeScan#2026Long'
$env:STF_ENABLE_SFTP = '1'
$env:STF_ENABLE_FTP = '1'
$env:STF_SFTP_PORT = '2222'
$env:STF_FTP_PORT = '2121'
$stop = Join-Path $root 'stop.flag'
if (Test-Path -LiteralPath $stop) { Remove-Item -LiteralPath $stop -Force }
$env:STF_STOP_FILE = $stop

function Wait-Port([int]$Port, [int]$Seconds) {
  $deadline = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $deadline) {
    try {
      $c = New-Object System.Net.Sockets.TcpClient
      $c.Connect('127.0.0.1', $Port)
      $c.Close()
      return
    } catch {
      Start-Sleep -Milliseconds 200
    }
  }
  throw "port $Port did not open"
}

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $exe
$psi.Arguments = '--headless'
$psi.UseShellExecute = $false
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
foreach ($key in @('STF_DATA_DIR','STF_SCAN_FOLDER','STF_USER','STF_PASSWORD','STF_ENABLE_SFTP','STF_ENABLE_FTP','STF_SFTP_PORT','STF_FTP_PORT','STF_STOP_FILE')) {
  $psi.Environment[$key] = [string](Get-Item "Env:$key").Value
}
$proc = [System.Diagnostics.Process]::Start($psi)
try {
  Wait-Port 2222 20
  Wait-Port 2121 20

  python -c "import ftplib,sys; ftp=ftplib.FTP(); ftp.connect('127.0.0.1',2121,timeout=10); 
try:
    ftp.login('office.scan','wrong-password');
    raise SystemExit('FTP wrong password was accepted')
except ftplib.error_perm:
    print('FTP_BAD_PASSWORD_OK')
ftp.login('office.scan','OfficeScan#2026Long')
ftp.set_pasv(True)
from io import BytesIO
ftp.storbinary('STOR 掃描測試.txt', BytesIO('中文內容'.encode('utf-8')))
try:
    ftp.storbinary('STOR ../escape.txt', BytesIO(b'no'))
    raise SystemExit('FTP escape was accepted')
except Exception as e:
    print('FTP_ESCAPE_REJECTED', type(e).__name__)
ftp.quit()
"
  if ($LASTEXITCODE -ne 0) { throw 'FTP client checks failed' }
  $saved = Join-Path $scans '掃描測試.txt'
  if (-not (Test-Path -LiteralPath $saved)) { throw 'FTP Chinese file missing' }
  if ((Get-Content -LiteralPath $saved -Raw -Encoding UTF8) -notlike '*中文內容*') { throw 'FTP Chinese content mismatch' }

  python -c @"
import socket, struct, time
s = socket.create_connection(('127.0.0.1', 2121), 10)
f = s.makefile('rwb', buffering=0)
def readline():
    buf = b''
    while not buf.endswith(b'\n'):
        chunk = f.read(1)
        if not chunk:
            break
        buf += chunk
    return buf.decode('utf-8', 'replace')
print(readline())
f.write(b'USER office.scan\r\n'); print(readline())
f.write(b'PASS OfficeScan#2026Long\r\n'); print(readline())
f.write(b'PASV\r\n')
pasv = readline(); print(pasv)
inside = pasv[pasv.find('(')+1:pasv.find(')')]
parts = [int(x) for x in inside.split(',')]
port = parts[4]*256 + parts[5]
f.write(b'STOR interrupted.pdf\r\n'); print(readline())
d = socket.create_connection(('127.0.0.1', port), 10)
d.sendall(b'%PDF-partial')
d.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack('ii', 1, 0))
d.close()
s.close()
time.sleep(0.5)
"@
  if (Test-Path -LiteralPath (Join-Path $scans 'interrupted.pdf')) { throw 'interrupted FTP upload appeared as a finished file' }
  Write-Host 'FTP_INTERRUPT_OK'

  python -c "import paramiko, io, sys
client = paramiko.SSHClient()
client.set_missing_host_key_policy(paramiko.AutoAddPolicy())
try:
    client.connect('127.0.0.1', port=2222, username='office.scan', password='wrong', timeout=10, allow_agent=False, look_for_keys=False)
    raise SystemExit('SFTP wrong password was accepted')
except paramiko.AuthenticationException:
    print('SFTP_BAD_PASSWORD_OK')
client.connect('127.0.0.1', port=2222, username='office.scan', password='OfficeScan#2026Long', timeout=10, allow_agent=False, look_for_keys=False)
sftp = client.open_sftp()
pdf = b'%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n'
sftp.putfo(io.BytesIO(pdf), '多頁掃描.pdf')
try:
    sftp.putfo(io.BytesIO(b'no'), '../escape-sftp.txt')
    raise SystemExit('SFTP escape was accepted')
except Exception as e:
    print('SFTP_ESCAPE_REJECTED', type(e).__name__)
# interrupted upload: open, write partial, close transport without finishing cleanly
handle = sftp.file('未完成.pdf', 'wb')
handle.write(b'%PDF-partial')
client.close()
print('SFTP_UPLOAD_OK')
"
  if ($LASTEXITCODE -ne 0) { throw 'SFTP client checks failed' }
  $pdf = Join-Path $scans '多頁掃描.pdf'
  $deadline = (Get-Date).AddSeconds(8)
  while (-not (Test-Path -LiteralPath $pdf) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  if (-not (Test-Path -LiteralPath $pdf)) { throw 'SFTP Chinese PDF missing' }
  Start-Sleep -Seconds 1
  if (Test-Path -LiteralPath (Join-Path $scans '未完成.pdf')) { throw 'interrupted SFTP upload appeared as a finished file' }
  Write-Host 'SFTP_OK'
}
finally {
  Set-Content -LiteralPath $stop -Value 'stop' -Encoding ASCII
  if (-not $proc.WaitForExit(8000)) { $proc.Kill() }
}

# SMB setup, write as dedicated account, undo
$share = 'StFCiShare'
try {
$user = 'Scan.Office'
$user = 'Scan.Office'
$pass = 'BlueRiver#2026Long'
$smbFolder = Join-Path $env:RUNNER_TEMP 'StF SMB 掃描'
New-Item -ItemType Directory -Path $smbFolder -Force | Out-Null
$env:STF_SCAN_FOLDER = $smbFolder
$env:STF_SMB_SHARE = $share
$env:STF_SMB_USER = $user
$env:STF_SMB_PASSWORD = $pass
cmd /c "net share $share /delete /y" | Out-Null
cmd /c "net user $user /delete" | Out-Null
# A pre-existing account must be refused, and its old password must keep working.
$keepUser = 'StFKeepMe'
$keepPass = 'KeepOldPass#9'
cmd /c "net user $keepUser /delete" | Out-Null
$createdKeep = cmd /c "net user $keepUser $keepPass /add"
Write-Host $createdKeep
if ($LASTEXITCODE -ne 0) { throw 'could not create the pre-existing test account' }
$env:STF_SMB_USER = $keepUser
$env:STF_SMB_PASSWORD = 'ShouldNotApply#9'
$refuse = & $exe --smb-setup 2>&1 | Out-String
Write-Host $refuse
if ($LASTEXITCODE -eq 0 -or $refuse -like '*SMB_SETUP_OK*') { throw 'setup changed or accepted a pre-existing account' }
if ($refuse -notlike '*不會更改既有帳戶*') { throw "refusal message was not the expected Chinese text`n$refuse" }
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class StFLogon {
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
  public static extern bool LogonUser(string user, string domain, string pass, int type, int provider, out IntPtr token);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
}
"@
$token = [IntPtr]::Zero
$oldOk = [StFLogon]::LogonUser($keepUser, $env:COMPUTERNAME, $keepPass, 3, 0, [ref]$token)
if ($token -ne [IntPtr]::Zero) { [void][StFLogon]::CloseHandle($token) }
if (-not $oldOk) { throw 'pre-existing account old password no longer works' }
$token = [IntPtr]::Zero
$newOk = [StFLogon]::LogonUser($keepUser, $env:COMPUTERNAME, 'ShouldNotApply#9', 3, 0, [ref]$token)
if ($token -ne [IntPtr]::Zero) { [void][StFLogon]::CloseHandle($token) }
if ($newOk) { throw 'pre-existing account accepted the password StF was told to use' }
cmd /c "net user $keepUser /delete" | Out-Null
Write-Host 'SMB_EXISTING_ACCOUNT_OK'

# A password that contains the account name must be refused, and must not leave an account or share.
$env:STF_SMB_USER = $user
$env:STF_SMB_PASSWORD = 'OfficeScan#2026Long'
$named = & $exe --smb-setup 2>&1 | Out-String
Write-Host $named
if ($LASTEXITCODE -eq 0 -or $named -like '*SMB_SETUP_OK*') { throw 'setup accepted a password that contains the account name' }
if ($named -notlike '*帳戶名稱*') { throw "account-name refusal was unclear`n$named" }
$leftUser = cmd /c "net user $user"
if ($LASTEXITCODE -eq 0) { throw 'failed setup left the account behind' }
if (Get-SmbShare -Name $share -ErrorAction SilentlyContinue) { throw 'failed setup left the share behind' }
Write-Host 'SMB_ACCOUNT_NAME_PASSWORD_OK'

$env:STF_SMB_USER = $user
$env:STF_SMB_PASSWORD = $pass
$setup = & $exe --smb-setup | Out-String
Write-Host $setup
if ($setup -notlike '*SMB_SETUP_OK*') { throw "SMB setup failed`n$setup" }
# Second setup must keep ownership, and a password longer than 14 characters must not hang.
$pass2 = 'BlueRiver#2026Longer'
$env:STF_SMB_PASSWORD = $pass2
$setup2 = & $exe --smb-setup | Out-String
Write-Host $setup2
if ($setup2 -notlike '*SMB_SETUP_OK*') { throw "second SMB setup failed`n$setup2" }
$pass = $pass2
if (-not (Get-SmbShare -Name $share -ErrorAction SilentlyContinue)) { throw 'SMB share missing after setup' }
$rule = netsh advfirewall firewall show rule name=StF-SMB-In | Out-String
if ($rule -notlike '*StF-SMB-In*') { throw 'SMB firewall rule missing' }
$unc = "\\localhost\$share"
cmd /c "net use $unc /delete /y" | Out-Null
$mapped = cmd /c "net use $unc /user:$user $pass"
Write-Host $mapped
$written = Join-Path $unc 'smb-from-account.txt'
Set-Content -LiteralPath $written -Value 'smb-ok' -Encoding ASCII
if (-not (Test-Path -LiteralPath (Join-Path $smbFolder 'smb-from-account.txt'))) { throw 'dedicated account could not write through the share' }
cmd /c "net use $unc /delete /y" | Out-Null
$undo = & $exe --smb-undo | Out-String
Write-Host $undo
if ($undo -notlike '*SMB_UNDO_OK*') { throw "SMB undo failed`n$undo" }
if (Get-SmbShare -Name $share -ErrorAction SilentlyContinue) { throw 'SMB share still exists after undo' }
$stillUser = cmd /c "net user $user"
if ($LASTEXITCODE -eq 0) { throw 'dedicated account still exists after undo' }
$ruleAfter = netsh advfirewall firewall show rule name=StF-SMB-In | Out-String
if ($ruleAfter -like '*StF-SMB-In*' -and $ruleAfter -notlike '*No rules match*' -and $ruleAfter -notlike '*找不到*' -and $ruleAfter -notlike '*No rules*') {
  # netsh prints a message when the rule is gone; fail only if the rule name is still listed as a rule.
  if ($ruleAfter -match 'Rule Name:\s+StF-SMB-In') { throw 'SMB firewall rule still exists after undo' }
}
Write-Host 'SMB_OK'
Write-Host 'E2E_OK'
} finally {
  & $exe --smb-undo | Out-Null
  cmd /c "net share StFCiShare /delete /y" | Out-Null
  cmd /c "net user Scan.Office /delete" | Out-Null
}
