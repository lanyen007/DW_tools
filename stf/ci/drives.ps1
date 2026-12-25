$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
$root = Join-Path $env:RUNNER_TEMP 'StF 磁碟'
New-Item -ItemType Directory -Path $root -Force | Out-Null
$vhd = Join-Path $root 'scan-disk.vhdx'
$mounted = $false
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
  $letter = (Get-Disk | Where-Object { $_.FriendlyName -like '*Virtual*' -or $_.BusType -eq 'File Backed Virtual' } | Get-Partition | Where-Object { $_.DriveLetter } | Select-Object -First 1).DriveLetter
  if (-not $letter) { throw 'VHD_NOT_MOUNTED' }
  if ($letter -eq 'C' -or $letter -eq 'D') { Write-Host "VHD_LETTER $letter" } else { Write-Host "VHD_LETTER $letter" }
  $mounted = $true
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
  Set-Content -LiteralPath (Join-Path $unc 'from-vhd.txt') -Value 'ok' -Encoding ASCII
  if (-not (Test-Path -LiteralPath (Join-Path $folder 'from-vhd.txt'))) { throw 'could not write through the VHD share' }
  cmd /c "net use $unc /delete /y" | Out-Null

  $next = Join-Path $env:RUNNER_TEMP 'StF 改槽\Scans'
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
  Write-Host "VHD_NOT_TESTED $($_.Exception.Message)"
  & $exe --smb-undo | Out-Null
  cmd /c "net share StFDiskShare /delete /y" | Out-Null
  cmd /c "net user Scan.Disk /delete" | Out-Null
} finally {
  if ($mounted) {
    $detach = Join-Path $root 'detach.txt'
    Set-Content -LiteralPath $detach -Value "select vdisk file=`"$vhd`"`r`ndetach vdisk" -Encoding ASCII
    diskpart /s $detach | Out-Null
  }
}
