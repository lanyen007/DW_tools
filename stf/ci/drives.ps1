$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = 'C:\stf-ci-vhd'
New-Item -ItemType Directory -Path $root -Force | Out-Null
$vhd = Join-Path $root 'scan-disk.vhdx'
$mounted = $false
$letter = $null

function Clear-DiskShare {
  & $exe --smb-undo | Out-Null
  cmd /c "net share StFDiskShare /delete /y" | Out-Null
  cmd /c "net user Scan.Disk /delete" | Out-Null
}

try {
  $script = @"
create vdisk file="$vhd" maximum=64 type=expandable
select vdisk file="$vhd"
attach vdisk
create partition primary
format fs=ntfs quick label=StFScan
assign
"@
  $diskpart = Join-Path $root 'diskpart.txt'
  Set-Content -LiteralPath $diskpart -Value $script -Encoding ASCII
  $out = diskpart /s $diskpart | Out-String
  Write-Host $out
  if ($LASTEXITCODE -ne 0 -or $out -like '*encountered an error*') {
    throw "diskpart failed: $out"
  }
  $disk = Get-Disk | Where-Object { $_.FriendlyName -like '*Virtual*' -or $_.BusType -eq 'File Backed Virtual' } | Select-Object -First 1
  if (-not $disk) { throw 'virtual disk was not attached' }
  $part = Get-Partition -DiskNumber $disk.Number | Where-Object { $_.DriveLetter } | Select-Object -First 1
  if (-not $part) { throw 'virtual disk has no drive letter' }
  $letter = [string]$part.DriveLetter
  if ($letter -eq 'C') { throw "virtual disk was assigned C, which is not a second disk" }
  Write-Host "VHD_LETTER $letter"
  $mounted = $true
} catch {
  Write-Host "VHD_NOT_TESTED $($_.Exception.Message)"
  $mounted = $false
}

if ($mounted) {
  try {
    $folder = "${letter}:\Scans"
    $data = Join-Path $root 'data'
    New-Item -ItemType Directory -Path $data -Force | Out-Null
    $env:STF_DATA_DIR = $data
    $env:STF_SCAN_FOLDER = $folder
    $env:STF_SMB_SHARE = 'StFDiskShare'
    $env:STF_SMB_USER = 'Scan.Disk'
    $env:STF_SMB_PASSWORD = 'BlueRiver#9'
    $setup = & $exe --smb-setup | Out-String
    Write-Host $setup
    if ($setup -notlike '*SMB_SETUP_OK*') { throw "VHD share setup failed`n$setup" }
    $unc = '\\localhost\StFDiskShare'
    cmd /c "net use $unc /delete /y" | Out-Null
    cmd /c "net use $unc /user:Scan.Disk BlueRiver#9" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'could not open the VHD share' }
    Set-Content -LiteralPath (Join-Path $unc 'from-vhd.txt') -Value 'ok' -Encoding ASCII
    if (-not (Test-Path -LiteralPath (Join-Path $folder 'from-vhd.txt'))) { throw 'could not write through the VHD share' }
    cmd /c "net use $unc /delete /y" | Out-Null

    $next = 'C:\stf-ci-vhd\moved-scans'
    New-Item -ItemType Directory -Path $next -Force | Out-Null
    $env:STF_SCAN_FOLDER = $next
    $moved = & $exe --smb-retarget | Out-String
    Write-Host $moved
    if ($moved -notlike '*SMB_RETARGET_OK*') { throw "retarget failed`n$moved" }
    cmd /c "net use $unc /user:Scan.Disk BlueRiver#9" | Out-Null
    Set-Content -LiteralPath (Join-Path $unc 'after-move.txt') -Value 'ok' -Encoding ASCII
    if (-not (Test-Path -LiteralPath (Join-Path $next 'after-move.txt'))) { throw 'share did not move to the new folder' }
    if (-not (Test-Path -LiteralPath (Join-Path $folder 'from-vhd.txt'))) { throw 'old scan file was moved or deleted' }
    cmd /c "net use $unc /delete /y" | Out-Null
    $undo = & $exe --smb-undo | Out-String
    if ($undo -notlike '*SMB_UNDO_OK*') { throw "undo failed`n$undo" }
    if (Get-SmbShare -Name 'StFDiskShare' -ErrorAction SilentlyContinue) { throw 'share remained after undo' }
    Write-Host 'VHD_SHARE_OK'
  } catch {
    Clear-DiskShare
    throw
  }
}

# Separate from the VHD result: create on C and retarget to another folder on this runner.
$cData = Join-Path $root 'c-data'
$cFolder = 'C:\Scans'
$cNext = 'C:\stf-ci-vhd\c-moved'
New-Item -ItemType Directory -Path $cData, $cNext -Force | Out-Null
$env:STF_DATA_DIR = $cData
$env:STF_SCAN_FOLDER = $cFolder
$env:STF_SMB_SHARE = 'StFDiskShare'
$env:STF_SMB_USER = 'Scan.Disk'
$env:STF_SMB_PASSWORD = 'BlueRiver#9'
try {
  $setup = & $exe --smb-setup | Out-String
  Write-Host $setup
  if ($setup -notlike '*SMB_SETUP_OK*') { throw "C share setup failed`n$setup" }
  $unc = '\\localhost\StFDiskShare'
  cmd /c "net use $unc /delete /y" | Out-Null
  $mapped = cmd /c "net use $unc /user:Scan.Disk BlueRiver#9" | Out-String
  Write-Host $mapped
  if ($LASTEXITCODE -ne 0) { throw 'could not open the C share' }
  try {
    Set-Content -LiteralPath (Join-Path $unc 'from-c.txt') -Value 'ok' -Encoding ASCII
  } catch {
    Write-Host 'C_SHARE_ACL'
    icacls $cFolder | Out-Host
    Get-SmbShare -Name 'StFDiskShare' | Format-List Name, Path, FolderEnumerationMode | Out-Host
    Get-SmbShareAccess -Name 'StFDiskShare' | Out-Host
    Get-Item -LiteralPath $cFolder | Format-List FullName, Attributes | Out-Host
    Get-SmbSession | Format-Table ClientComputerName, ClientUserName, NumOpens -AutoSize | Out-Host
    Add-Type @"
using System;
using System.Runtime.InteropServices;
public class StFImpersonate {
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
  public static extern bool LogonUser(string user, string domain, string pass, int type, int provider, out IntPtr token);
  [DllImport("advapi32.dll", SetLastError=true)] public static extern bool ImpersonateLoggedOnUser(IntPtr token);
  [DllImport("advapi32.dll", SetLastError=true)] public static extern bool RevertToSelf();
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
}
"@
    $token = [IntPtr]::Zero
    $logged = [StFImpersonate]::LogonUser('Scan.Disk', $env:COMPUTERNAME, $env:STF_SMB_PASSWORD, 2, 0, [ref]$token)
    if ($logged -and [StFImpersonate]::ImpersonateLoggedOnUser($token)) {
      try {
        [System.IO.File]::WriteAllText((Join-Path $cFolder 'local-as-user.txt'), 'ok')
        Write-Host 'C_LOCAL_WRITE_AS_USER_OK'
      } catch {
        Write-Host "C_LOCAL_WRITE_AS_USER_FAILED $($_.Exception.Message)"
      } finally {
        [void][StFImpersonate]::RevertToSelf()
      }
    } else {
      Write-Host 'C_LOCAL_LOGON_FAILED'
    }
    if ($token -ne [IntPtr]::Zero) { [void][StFImpersonate]::CloseHandle($token) }
    $alt = '\\127.0.0.1\StFDiskShare\from-c.txt'
    try {
      [System.IO.File]::WriteAllText($alt, 'ok')
      Write-Host 'C_SHARE_WRITE_VIA_IPV4'
    } catch {
      Write-Host "C_SHARE_IPV4_FAILED $($_.Exception.Message)"
      throw
    }
  }
  if (-not (Test-Path -LiteralPath (Join-Path $cFolder 'from-c.txt'))) { throw 'could not write through the C share' }
  cmd /c "net use $unc /delete /y" | Out-Null
  Write-Host 'C_SHARE_WRITE_OK'

  $env:STF_SCAN_FOLDER = $cNext
  $moved = & $exe --smb-retarget | Out-String
  Write-Host $moved
  if ($moved -notlike '*SMB_RETARGET_OK*') { throw "C retarget failed`n$moved" }
  cmd /c "net use $unc /user:Scan.Disk BlueRiver#9" | Out-Null
  Set-Content -LiteralPath (Join-Path $unc 'after-c-move.txt') -Value 'ok' -Encoding ASCII
  if (-not (Test-Path -LiteralPath (Join-Path $cNext 'after-c-move.txt'))) { throw 'share did not move off C:\Scans' }
  if (-not (Test-Path -LiteralPath (Join-Path $cFolder 'from-c.txt'))) { throw 'old C scan file was moved or deleted' }
  cmd /c "net use $unc /delete /y" | Out-Null
  $undo = & $exe --smb-undo | Out-String
  if ($undo -notlike '*SMB_UNDO_OK*') { throw "C undo failed`n$undo" }
  Write-Host 'C_RETARGET_OK'
} finally {
  Clear-DiskShare
  if ($mounted) {
    $detach = Join-Path $root 'detach.txt'
    Set-Content -LiteralPath $detach -Value "select vdisk file=`"$vhd`"`r`ndetach vdisk" -Encoding ASCII
    diskpart /s $detach | Out-Null
  }
}

if (-not $mounted) { Write-Host 'DRIVES_DONE_WITHOUT_VHD' } else { Write-Host 'DRIVES_OK' }
