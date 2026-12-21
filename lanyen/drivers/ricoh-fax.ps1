# lanyen.de Ricoh LAN-Fax driver install (enter IP)
# Usage:
#   irm https://lanyen007.github.io/DW_tools/lanyen/ricoh-fax | iex
# Args: $args[0] = printer IPv4; $args[1] = optional queue name
# Driver: Ricoh Enhanced LAN-Fax v15.5.0.0 (z07347L1f.exe)
# Verified package layout:
#   INF  = z07347L1f\DISK1\oemsetup.inf
#   Name = LAN-Fax Generic   ([Ricoh.NTamd64])
#   SFX  = WinRAR ZIP SFX; extract payload only (do not run RV_SETUP.exe)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
} catch {}

$BootstrapUrl = 'https://lanyen007.github.io/DW_tools/lanyen/ricoh-fax'
$DriverUrl = 'https://support.ricoh.com/bb/pub_e/dr_ut_e/0001346/0001346242/V15500/z07347L1f.exe'
$DriverFallbackUrls = @(
    'https://lanyen007.github.io/DW_tools/drivers/ricoh/RICOH_MP_2555-6055_X64_LAN-Fax.exe',
    'https://raw.githubusercontent.com/lanyen007/DW_tools/main/drivers/ricoh/RICOH_MP_2555-6055_X64_LAN-Fax.exe'
)
$DriverSha256 = '438f2f5f3de3fe0d52466360807cadaa9e5262cff0d681d2161a062f359a8745'
$DriverFileName = 'z07347L1f.exe'
$ExpectedInfRel = 'z07347L1f\DISK1\oemsetup.inf'
$ExpectedDriverName = 'LAN-Fax Generic'
$ExpectedDriverVer = '15.5.0.0'
$LanguageMonitorDll = 'rictW0lm.dll'

$IsWindowsOs = $true
try {
    if ($PSVersionTable.PSEdition -eq 'Core' -and -not $IsWindows) { $IsWindowsOs = $false }
} catch {}
if ($env:OS -notmatch 'Windows' -and $PSVersionTable.Platform -eq 'Unix') { $IsWindowsOs = $false }

function Write-Info([string]$Message) { Write-Host $Message -ForegroundColor Cyan }
function Write-Ok([string]$Message) { Write-Host $Message -ForegroundColor Green }
function Write-WarnMsg([string]$Message) { Write-Host $Message -ForegroundColor Yellow }
function Write-ErrMsg([string]$Message) { Write-Host $Message -ForegroundColor Red }

function Get-FlgUiIsZh {
    try {
        $n = [string](Get-UICulture).Name
        if ([string]::IsNullOrWhiteSpace($n)) { $n = [string](Get-Culture).Name }
        if ([string]::IsNullOrWhiteSpace($n)) { $n = [string][CultureInfo]::CurrentUICulture.Name }
        return ($n -match '^(?i)zh')
    } catch {
        try { return ([string](Get-Culture).Name -match '^(?i)zh') } catch { return $true }
    }
}
if (-not (Get-Variable -Name FlgIsZh -Scope Script -ErrorAction SilentlyContinue)) {
    $script:FlgIsZh = Get-FlgUiIsZh
}
function Get-FlgT([string]$Zh, [string]$En) {
    if ($script:FlgIsZh) { return $Zh } else { return $En }
}
function Get-FlgExitLabel {
    if ($env:FLG_FROM_MENU -eq '1') { return (Get-FlgT '回到上一頁' 'Back') }
    return (Get-FlgT '離開' 'Exit')
}

function Test-IsAdmin {
    if (-not $IsWindowsOs) { return $true }
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($id)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Test-Is64BitOs {
    if (-not $IsWindowsOs) { return $true }
    try { return [Environment]::Is64BitOperatingSystem } catch { return $true }
}

function Test-Is64BitProcess {
    if (-not $IsWindowsOs) { return $true }
    try { return [Environment]::Is64BitProcess } catch { return $true }
}

function Get-NativePowerShellPath {
    $sysnative = Join-Path $env:windir 'SysNative\WindowsPowerShell\v1.0\powershell.exe'
    if (Test-Path -LiteralPath $sysnative) { return $sysnative }
    return (Join-Path $env:windir 'System32\WindowsPowerShell\v1.0\powershell.exe')
}

function Get-PnputilPath {
    $sysnative = Join-Path $env:windir 'SysNative\pnputil.exe'
    if (Test-Path -LiteralPath $sysnative) { return $sysnative }
    return (Join-Path $env:windir 'System32\pnputil.exe')
}

function ConvertTo-SingleQuoted([string]$Text) {
    if ($null -eq $Text) { return "''" }
    return ("'" + $Text.Replace("'", "''") + "'")
}

function Request-Elevation {
    Write-WarnMsg (Get-FlgT '需要系統管理員權限才能安裝傳真驅動，即將跳出 UAC 提示…' 'Administrator rights are required to install the fax driver. A UAC prompt will appear...')
    $parts = @()
    foreach ($a in $args) {
        $parts += (ConvertTo-SingleQuoted ([string]$a))
    }
    $argStr = $parts -join ' '
    $preamble = "`$env:FLG_RICOH_FAX_ELEVATED='1'; "
    $inner = $preamble + "& ([scriptblock]::Create(((New-Object Net.WebClient).DownloadString('$BootstrapUrl')))) $argStr"
    $ps = Get-NativePowerShellPath
    $argList = "-NoProfile -ExecutionPolicy Bypass -Command `"$inner`""
    try {
        Start-Process -FilePath $ps -Verb RunAs -ArgumentList $argList | Out-Null
        Write-Info (Get-FlgT '已啟動提權視窗，請在新視窗完成安裝。' 'An elevated window was started. Finish the install there.')
    } catch {
        Write-ErrMsg ((Get-FlgT '無法提權：' 'Elevation failed: ') + $_.Exception.Message)
        Write-Host (Get-FlgT '請以「系統管理員」開啟 PowerShell 後再執行一次。' 'Open PowerShell as Administrator and run this again.') -ForegroundColor Yellow
    }
}

function Request-Native64BitProcess {
    Write-WarnMsg (Get-FlgT '目前是 32 位元 PowerShell，改以 64 位元 PowerShell 重新執行…' 'This is 32-bit PowerShell. Restarting in 64-bit PowerShell...')
    $parts = @()
    foreach ($a in $args) {
        $parts += (ConvertTo-SingleQuoted ([string]$a))
    }
    $argStr = $parts -join ' '
    $preamble = ''
    if ($env:FLG_FROM_MENU -eq '1') { $preamble += "`$env:FLG_FROM_MENU='1'; " }
    if ($env:FLG_RICOH_FAX_ELEVATED -eq '1') { $preamble += "`$env:FLG_RICOH_FAX_ELEVATED='1'; " }
    $inner = $preamble + "& ([scriptblock]::Create(((New-Object Net.WebClient).DownloadString('$BootstrapUrl')))) $argStr"
    $ps = Get-NativePowerShellPath
    $argList = "-NoProfile -ExecutionPolicy Bypass -Command `"$inner`""
    try {
        if (Test-IsAdmin) {
            Start-Process -FilePath $ps -ArgumentList $argList -Wait | Out-Null
        } else {
            Start-Process -FilePath $ps -Verb RunAs -ArgumentList $argList | Out-Null
        }
        Write-Info (Get-FlgT '已改在 64 位元 PowerShell 執行。' 'Continued in 64-bit PowerShell.')
    } catch {
        Write-ErrMsg ((Get-FlgT '無法啟動 64 位元 PowerShell：' 'Could not start 64-bit PowerShell: ') + $_.Exception.Message)
    }
}

function Test-Ipv4Address([string]$Ip) {
    if ([string]::IsNullOrWhiteSpace($Ip)) { return $false }
    $m = [regex]::Match($Ip.Trim(), '^(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)$')
    return $m.Success
}

function Get-PrinterIpFromArgsOrPrompt {
    $ip = ''
    if ($script:ArgIp) { $ip = $script:ArgIp }
    while (-not (Test-Ipv4Address $ip)) {
        if ($ip) { Write-WarnMsg ((Get-FlgT 'IP 格式不正確：' 'Invalid IP: ') + $ip) }
        $hint = Get-FlgExitLabel
        $prompt = Get-FlgT '請輸入事務機 IP（例如 192.168.1.50；空白或 0 = {0}）' 'Enter the MFP IP (for example 192.168.1.50; blank or 0 = {0})'
        $ip = Read-Host ($prompt -f $hint)
        if ([string]::IsNullOrWhiteSpace($ip) -or $ip.Trim() -eq '0') {
            return $null
        }
    }
    return $ip.Trim()
}

function Test-PrinterReachable([string]$Ip) {
    Write-Info ((Get-FlgT '檢查連線 ' 'Checking connectivity ') + $Ip + ' ...')
    $pingOk = $false
    try {
        if ($IsWindowsOs) {
            $pingOk = Test-Connection -ComputerName $Ip -Count 1 -Quiet -ErrorAction SilentlyContinue
        } else {
            & ping -c 1 -W 2 $Ip 2>$null | Out-Null
            if ($LASTEXITCODE -eq 0) { $pingOk = $true }
        }
    } catch {}
    if ($pingOk) {
        Write-Ok (Get-FlgT 'Ping 成功' 'Ping succeeded')
    } else {
        Write-WarnMsg (Get-FlgT 'Ping 失敗（部分機台會關閉 ICMP，可略過）' 'Ping failed (some devices disable ICMP; continuing)')
    }

    $tcpOk = $false
    try {
        $client = New-Object System.Net.Sockets.TcpClient
        $iar = $client.BeginConnect($Ip, 9100, $null, $null)
        $wait = $iar.AsyncWaitHandle.WaitOne(2000, $false)
        if ($wait -and $client.Connected) { $tcpOk = $true }
        try { $client.Close() } catch {}
    } catch {}
    if ($tcpOk) {
        Write-Ok (Get-FlgT 'TCP 9100（RAW）可連' 'TCP 9100 (RAW) is reachable')
    } else {
        Write-WarnMsg (Get-FlgT 'TCP 9100 無法連線（仍可繼續安裝驅動）' 'TCP 9100 is not reachable (driver install can still continue)')
    }
}

function Get-FileSha256([string]$Path) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $fs = [System.IO.File]::OpenRead($Path)
    try {
        $hash = $sha.ComputeHash($fs)
        return ([BitConverter]::ToString($hash) -replace '-', '').ToLowerInvariant()
    } finally {
        $fs.Close()
        $sha.Dispose()
    }
}

function Save-UrlToFile([string]$Url, [string]$DestPath) {
    $destDir = Split-Path -Parent $DestPath
    if ($destDir -and -not (Test-Path -LiteralPath $destDir)) {
        New-Item -ItemType Directory -Path $destDir -Force | Out-Null
    }
    $wc = New-Object Net.WebClient
    try {
        $wc.DownloadFile($Url, $DestPath)
    } finally {
        $wc.Dispose()
    }
    if (-not (Test-Path -LiteralPath $DestPath)) {
        throw ((Get-FlgT '下載失敗：找不到檔案。' 'Download failed: file not found.') + ' ' + $Url)
    }
}

function Get-RicohFaxDriverPackage([string]$DestPath) {
    $urls = @($DriverUrl) + @($DriverFallbackUrls)
    $lastError = $null
    foreach ($url in $urls) {
        try {
            Write-Info ((Get-FlgT '下載 Ricoh LAN-Fax 驅動：' 'Downloading Ricoh LAN-Fax driver: ') + $url)
            if (Test-Path -LiteralPath $DestPath) {
                Remove-Item -LiteralPath $DestPath -Force -ErrorAction SilentlyContinue
            }
            Save-UrlToFile -Url $url -DestPath $DestPath
            $actual = Get-FileSha256 $DestPath
            if ($actual -ne $DriverSha256) {
                throw ((Get-FlgT 'SHA256 不符' 'SHA256 mismatch') + "`n  " + (Get-FlgT '期望：' 'Expected: ') + $DriverSha256 + "`n  " + (Get-FlgT '實際：' 'Actual: ') + $actual)
            }
            Write-Ok (Get-FlgT 'SHA256 正確' 'SHA256 matched')
            return
        } catch {
            $lastError = $_.Exception.Message
            Write-WarnMsg ((Get-FlgT '此來源失敗：' 'This source failed: ') + $lastError)
        }
    }
    throw ((Get-FlgT '無法下載 Ricoh LAN-Fax 驅動。' 'Could not download the Ricoh LAN-Fax driver.') + ' ' + $lastError)
}

function Find-ZipEocdOffset([byte[]]$Bytes) {
    $min = [Math]::Max(0, $Bytes.Length - 65557)
    for ($i = $Bytes.Length - 22; $i -ge $min; $i--) {
        if ($Bytes[$i] -eq 0x50 -and $Bytes[$i + 1] -eq 0x4B -and $Bytes[$i + 2] -eq 0x05 -and $Bytes[$i + 3] -eq 0x06) {
            return $i
        }
    }
    return -1
}

function Expand-ZipWithDotNet([string]$ArchivePath, [string]$DestDir) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction Stop
    if (Test-Path -LiteralPath $DestDir) {
        Remove-Item -LiteralPath $DestDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    [System.IO.Compression.ZipFile]::ExtractToDirectory($ArchivePath, $DestDir)
}

function Expand-CarvedZipPayload([string]$ArchivePath, [string]$DestDir, [string]$WorkDir) {
    # Keep the SFX stub so ZIP offsets stay valid; drop the Authenticode trailer after EOCD.
    $bytes = [IO.File]::ReadAllBytes($ArchivePath)
    $eocd = Find-ZipEocdOffset $bytes
    if ($eocd -lt 0) { throw (Get-FlgT '找不到 ZIP 結尾紀錄，無法解開自解壓檔。' 'ZIP end-of-central-directory record not found.') }
    $commentLen = [BitConverter]::ToUInt16($bytes, $eocd + 20)
    $zipEnd = $eocd + 22 + $commentLen
    if ($zipEnd -le 0 -or $zipEnd -gt $bytes.Length) {
        throw (Get-FlgT '自解壓檔內找不到 ZIP 內容。' 'ZIP payload not found inside the self-extracting file.')
    }
    $zipPath = Join-Path $WorkDir 'payload-trimmed.exe'
    $fs = [IO.File]::Create($zipPath)
    try {
        $fs.Write($bytes, 0, $zipEnd)
    } finally {
        $fs.Close()
    }
    try {
        Expand-ZipWithDotNet -ArchivePath $zipPath -DestDir $DestDir
    } catch {
        $zipCopy = Join-Path $WorkDir 'payload.zip'
        Copy-Item -LiteralPath $zipPath -Destination $zipCopy -Force
        if (Test-Path -LiteralPath $DestDir) {
            Remove-Item -LiteralPath $DestDir -Recurse -Force -ErrorAction SilentlyContinue
        }
        if (Get-Command Expand-Archive -ErrorAction SilentlyContinue) {
            Expand-Archive -LiteralPath $zipCopy -DestinationPath $DestDir -Force
        } else {
            throw
        }
    }
}

function Find-SevenZip {
    $candidates = New-Object System.Collections.ArrayList
    if ($env:ProgramFiles) { [void]$candidates.Add((Join-Path $env:ProgramFiles '7-Zip\7z.exe')) }
    if (${env:ProgramFiles(x86)}) { [void]$candidates.Add((Join-Path ${env:ProgramFiles(x86)} '7-Zip\7z.exe')) }
    foreach ($name in @('7z', '7za', '7zz')) {
        $cmd = Get-Command $name -ErrorAction SilentlyContinue
        if ($cmd -and $cmd.Source) { [void]$candidates.Add([string]$cmd.Source) }
    }
    foreach ($p in $candidates) {
        if ($p -and (Test-Path -LiteralPath $p)) { return $p }
    }
    return $null
}

function Expand-RicohFaxArchive([string]$ArchivePath, [string]$DestDir, [string]$WorkDir) {
    Write-Info (Get-FlgT '解開驅動自解壓檔（只取 ZIP 內容，不執行 RV_SETUP.exe）…' 'Extracting the driver package (ZIP payload only; RV_SETUP.exe is not run)...')
    if (Test-Path -LiteralPath $DestDir) {
        Remove-Item -LiteralPath $DestDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    New-Item -ItemType Directory -Path $DestDir -Force | Out-Null

    $errors = New-Object System.Collections.ArrayList
    try {
        Expand-ZipWithDotNet -ArchivePath $ArchivePath -DestDir $DestDir
        Write-Ok (Get-FlgT '已用內建 ZIP 解開。' 'Extracted with the built-in ZIP API.')
        return
    } catch {
        [void]$errors.Add('ZipFile: ' + $_.Exception.Message)
        if (Test-Path -LiteralPath $DestDir) {
            Remove-Item -LiteralPath $DestDir -Recurse -Force -ErrorAction SilentlyContinue
        }
        New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
    }

    try {
        Expand-CarvedZipPayload -ArchivePath $ArchivePath -DestDir $DestDir -WorkDir $WorkDir
        Write-Ok (Get-FlgT '已切開 ZIP 內容後解開。' 'Extracted after carving the ZIP payload.')
        return
    } catch {
        [void]$errors.Add('CarveZip: ' + $_.Exception.Message)
    }

    $seven = Find-SevenZip
    if ($seven) {
        try {
            if (Test-Path -LiteralPath $DestDir) {
                Remove-Item -LiteralPath $DestDir -Recurse -Force -ErrorAction SilentlyContinue
            }
            New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
            $outArg = '-o' + $DestDir
            & $seven x -y $outArg $ArchivePath | Out-Null
            if ($LASTEXITCODE -ne 0 -and $null -ne $LASTEXITCODE) {
                throw ("7z exit " + $LASTEXITCODE)
            }
            Write-Ok (Get-FlgT '已用 7-Zip 解開。' 'Extracted with 7-Zip.')
            return
        } catch {
            [void]$errors.Add('7z: ' + $_.Exception.Message)
        }
    }

    throw ((Get-FlgT '無法靜默解開驅動檔。' 'Could not silently extract the driver package.') + ' ' + ($errors -join ' | '))
}

function Find-LanFaxInf([string]$ExtractDir) {
    $direct = Join-Path $ExtractDir $ExpectedInfRel
    if (Test-Path -LiteralPath $direct) { return $direct }
    $found = Get-ChildItem -Path $ExtractDir -Filter 'oemsetup.inf' -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '[\\/]DISK1[\\/]oemsetup\.inf$' } |
        Select-Object -First 1
    if ($found) { return $found.FullName }
    $any = Get-ChildItem -Path $ExtractDir -Filter '*.inf' -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($any) { return $any.FullName }
    throw ((Get-FlgT '找不到 INF：' 'INF not found: ') + $ExpectedInfRel)
}

function Get-LanFaxDriverNameFromInf([string]$InfPath) {
    $raw = [IO.File]::ReadAllText($InfPath)
    $inAmd64 = $false
    foreach ($line in ($raw -split "`r?`n")) {
        $trim = $line.Trim()
        if ($trim -match '^\[(.+)\]$') {
            $inAmd64 = ($Matches[1] -match '(?i)NTamd64')
            continue
        }
        if ($inAmd64 -and $trim -match '^"([^"]+)"\s*=') {
            return $Matches[1]
        }
    }
    throw (Get-FlgT 'INF 內找不到 64 位元驅動名稱。' '64-bit driver name not found in the INF.')
}

function Test-PrinterDriverInStore([string]$Name) {
    if ([string]::IsNullOrWhiteSpace($Name)) { return $false }
    $d = Get-PrinterDriver -Name $Name -ErrorAction SilentlyContinue
    return [bool]$d
}

function Find-InstalledLanFaxDriver([string]$PreferredName) {
    if (Test-PrinterDriverInStore $PreferredName) { return $PreferredName }
    $hit = Get-PrinterDriver -ErrorAction SilentlyContinue |
        Where-Object { [string]$_.Name -eq $PreferredName -or [string]$_.Name -match '(?i)^LAN-Fax Generic$' } |
        Select-Object -First 1
    if ($hit) { return [string]$hit.Name }
    return $null
}

function ConvertTo-CimFilterValue([string]$Text) {
    return $Text.Replace("'", "''")
}

function Repair-LanFaxTcpPort([string]$PortName, [string]$Ip) {
    Write-Info ((Get-FlgT '檢查標準 TCP/IP 連接埠設定：' 'Checking Standard TCP/IP port settings: ') + $PortName)
    $changed = $false
    try {
        $cim = Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_PrinterPort -Filter ("Name='" + (ConvertTo-CimFilterValue $PortName) + "'") -ErrorAction Stop
        if (-not $cim) { throw 'MSFT_PrinterPort not found' }
        $props = @{}
        if ($cim.PrinterHostAddress -and ([string]$cim.PrinterHostAddress -ne $Ip)) {
            Write-WarnMsg ((Get-FlgT '連接埠主機與輸入 IP 不同：' 'Port host differs from the entered IP: ') + $cim.PrinterHostAddress)
        }
        # Protocol 1 = RAW. Ricoh LAN-Fax uses Standard TCP/IP, RAW 9100, SNMP for bidirectional status.
        if ($null -ne $cim.Protocol -and [int]$cim.Protocol -ne 1) { $props['Protocol'] = 1; $changed = $true }
        if ($null -ne $cim.PortNumber -and [int]$cim.PortNumber -ne 9100) { $props['PortNumber'] = 9100; $changed = $true }
        if ($cim.PSObject.Properties['SNMPEnabled'] -and -not [bool]$cim.SNMPEnabled) { $props['SNMPEnabled'] = $true; $changed = $true }
        if ($cim.PSObject.Properties['SNMPCommunity'] -and [string]::IsNullOrWhiteSpace([string]$cim.SNMPCommunity)) {
            $props['SNMPCommunity'] = 'public'
            $changed = $true
        }
        if ($changed) {
            Set-CimInstance -InputObject $cim -Property $props -ErrorAction Stop
            Write-Ok (Get-FlgT '已調整連接埠：RAW、9100、啟用 SNMP。' 'Port updated: RAW, 9100, SNMP enabled.')
        } else {
            Write-Ok (Get-FlgT '連接埠已是 RAW 9100，且可供 LAN-Fax 使用。' 'Port is already RAW 9100 and usable for LAN-Fax.')
        }
    } catch {
        try {
            $w = Get-WmiObject -Class Win32_TCPIPPrinterPort -Filter ("Name='" + (ConvertTo-CimFilterValue $PortName) + "'") -ErrorAction Stop
            if ($w) {
                $w.Protocol = 1
                $w.PortNumber = 9100
                $w.SNMPEnabled = $true
                if ([string]::IsNullOrWhiteSpace([string]$w.SNMPCommunity)) { $w.SNMPCommunity = 'public' }
                $null = $w.Put()
                Write-Ok (Get-FlgT '已用 WMI 設定連接埠：RAW、9100、啟用 SNMP。' 'Port set through WMI: RAW, 9100, SNMP enabled.')
            } else {
                Write-WarnMsg (Get-FlgT '找不到 TCP/IP 連接埠物件，略過細部設定。' 'TCP/IP port object not found; skipped detailed port settings.')
            }
        } catch {
            Write-WarnMsg ((Get-FlgT '無法調整連接埠細部設定：' 'Could not adjust detailed port settings: ') + $_.Exception.Message)
        }
    }

    $port = Get-PrinterPort -Name $PortName -ErrorAction SilentlyContinue
    if ($port) {
        $desc = [string]$port.Description
        $monitorHint = $desc
        if ([string]::IsNullOrWhiteSpace($monitorHint)) { $monitorHint = [string]$port.Name }
        Write-Host ("  " + (Get-FlgT '連接埠：' 'Port: ') + $port.Name + "  " + $Ip) -ForegroundColor DarkGray
        if ($desc) { Write-Host ("  " + (Get-FlgT '描述：' 'Description: ') + $desc) -ForegroundColor DarkGray }
        if ($desc -and ($desc -notmatch '(?i)TCP/IP|Standard')) {
            Write-WarnMsg (Get-FlgT '此連接埠可能不是標準 TCP/IP 連接埠。LAN-Fax 需要標準 TCP/IP（TCPMON）。' 'This port may not be a Standard TCP/IP port. LAN-Fax needs Standard TCP/IP (TCPMON).')
        }
        if ($port.PSObject.Properties['PortNumber'] -and $port.PortNumber) {
            Write-Host ("  Protocol/PortNumber: " + $port.Protocol + " / " + $port.PortNumber) -ForegroundColor DarkGray
        }
    }
}

function Get-OrCreateLanFaxPort([string]$Ip) {
    $preferred = 'IP_' + $Ip
    $existing = Get-PrinterPort -Name $preferred -ErrorAction SilentlyContinue
    if ($existing) {
        $hostAddr = [string]$existing.PrinterHostAddress
        if ([string]::IsNullOrWhiteSpace($hostAddr) -or $hostAddr -eq $Ip) {
            Write-Ok ((Get-FlgT '重用既有連接埠：' 'Reusing existing port: ') + $preferred)
            Repair-LanFaxTcpPort -PortName $preferred -Ip $Ip
            return $preferred
        }
        Write-WarnMsg ((Get-FlgT '連接埠名稱已被其他主機使用：' 'Port name is already used by another host: ') + $preferred + ' -> ' + $hostAddr)
        $preferred = 'IP_' + $Ip + '_LAN-Fax'
    }

    $sameHost = @(Get-PrinterPort -ErrorAction SilentlyContinue | Where-Object {
        ([string]$_.PrinterHostAddress -eq $Ip) -and (
            ([string]$_.Description -match '(?i)TCP/IP') -or ([string]$_.Name -like 'IP_*')
        )
    })
    if ($sameHost.Count -gt 0) {
        $pick = [string]$sameHost[0].Name
        Write-Ok ((Get-FlgT '重用指向同一 IP 的標準 TCP/IP 連接埠：' 'Reusing Standard TCP/IP port for the same IP: ') + $pick)
        Repair-LanFaxTcpPort -PortName $pick -Ip $Ip
        return $pick
    }

    if (-not (Get-PrinterPort -Name $preferred -ErrorAction SilentlyContinue)) {
        Write-Info ((Get-FlgT '建立標準 TCP/IP 連接埠：' 'Creating Standard TCP/IP port: ') + $preferred)
        Add-PrinterPort -Name $preferred -PrinterHostAddress $Ip -ErrorAction Stop
        Write-Ok (Get-FlgT '連接埠已建立' 'Port created')
    } else {
        Write-Ok (Get-FlgT '連接埠已存在，略過建立' 'Port already exists; skipped create')
    }
    Repair-LanFaxTcpPort -PortName $preferred -Ip $Ip
    return $preferred
}

function Get-UniqueFaxQueueName([string]$BaseName, [string]$DriverName, [string]$PortName) {
    $existing = Get-Printer -Name $BaseName -ErrorAction SilentlyContinue
    if (-not $existing) { return @{ Name = $BaseName; Reuse = $false } }
    $sameDriver = ([string]$existing.DriverName -eq $DriverName)
    $samePort = ([string]$existing.PortName -eq $PortName)
    if ($sameDriver -and $samePort) {
        return @{ Name = $BaseName; Reuse = $true }
    }
    $n = 2
    while ($true) {
        $candidate = $BaseName + ' (' + $n + ')'
        $hit = Get-Printer -Name $candidate -ErrorAction SilentlyContinue
        if (-not $hit) { return @{ Name = $candidate; Reuse = $false } }
        $n++
        if ($n -gt 50) { throw (Get-FlgT '無法產生不衝突的傳真佇列名稱。' 'Could not find a free fax queue name.') }
    }
}

function Install-RicohFaxWindows([string]$Ip, [string]$PrinterName) {
    $work = Join-Path $env:TEMP ('FLG-RicohFax-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $work -Force | Out-Null
    $pkgPath = Join-Path $work $DriverFileName
    $extractDir = Join-Path $work 'extract'
    try {
        Get-RicohFaxDriverPackage -DestPath $pkgPath
        Expand-RicohFaxArchive -ArchivePath $pkgPath -DestDir $extractDir -WorkDir $work

        $infPath = Find-LanFaxInf $extractDir
        Write-Ok ((Get-FlgT 'INF：' 'INF: ') + $infPath)
        $infDriver = Get-LanFaxDriverNameFromInf $infPath
        Write-Ok ((Get-FlgT 'INF 64 位元驅動名稱：' 'INF 64-bit driver name: ') + $infDriver)
        if ($infDriver -ne $ExpectedDriverName) {
            Write-WarnMsg ((Get-FlgT 'INF 驅動名稱與預期不同，改用 INF 內名稱。預期：' 'INF driver name differs from the expected name; using the INF name. Expected: ') + $ExpectedDriverName)
        }
        $drvName = $infDriver

        $monitorPath = Join-Path (Split-Path -Parent $infPath) $LanguageMonitorDll
        if (Test-Path -LiteralPath ($monitorPath -replace '\.dll$', '.dl_')) {
            Write-Host ((Get-FlgT '語言模型監視器：' 'Language monitor: ') + $LanguageMonitorDll + (Get-FlgT '（由 INF 安裝）' ' (installed by the INF)')) -ForegroundColor DarkGray
        }

        Write-Info (Get-FlgT '安裝驅動套件（pnputil）…' 'Installing the driver package (pnputil)...')
        $pnpExe = Get-PnputilPath
        $pnp = & $pnpExe /add-driver $infPath /install 2>&1
        $pnp | ForEach-Object { Write-Host ("  " + $_) }
        $pnpCode = $LASTEXITCODE
        $inStore = [bool](Find-InstalledLanFaxDriver $drvName)
        if ($pnpCode -ne 0 -and $null -ne $pnpCode -and -not $inStore) {
            throw ((Get-FlgT 'pnputil 安裝驅動失敗（結束碼 {0}）。' 'pnputil failed to install the driver (exit code {0}).') -f $pnpCode)
        }
        if ($pnpCode -ne 0 -and $null -ne $pnpCode -and $inStore) {
            Write-WarnMsg ((Get-FlgT 'pnputil 結束碼：{0}（驅動已在存放區，繼續）' 'pnputil exit code: {0} (driver is already in the store; continuing)') -f $pnpCode)
        }

        Write-Info ((Get-FlgT '登錄印表機驅動：' 'Registering printer driver: ') + $drvName)
        $installedName = Find-InstalledLanFaxDriver $drvName
        if (-not $installedName) {
            Add-PrinterDriver -Name $drvName -ErrorAction Stop
            $installedName = $drvName
        } else {
            Write-Ok (Get-FlgT '驅動已存在，略過 Add-PrinterDriver' 'Driver already present; skipped Add-PrinterDriver')
            $drvName = $installedName
        }

        $portName = Get-OrCreateLanFaxPort -Ip $Ip
        $queue = Get-UniqueFaxQueueName -BaseName $PrinterName -DriverName $drvName -PortName $portName
        $finalName = [string]$queue.Name
        if ($queue.Reuse) {
            Write-Ok ((Get-FlgT '相同傳真佇列已存在，略過重建：' 'Matching fax queue already exists; skipped recreate: ') + $finalName)
        } else {
            Write-Info ((Get-FlgT '新增傳真佇列：' 'Adding fax queue: ') + $finalName)
            Add-Printer -Name $finalName -DriverName $drvName -PortName $portName -ErrorAction Stop
            Write-Ok (Get-FlgT '傳真佇列已新增' 'Fax queue added')
        }

        Write-Host ''
        Write-Ok (Get-FlgT 'Ricoh 傳真驅動安裝完成。' 'Ricoh fax driver install completed.')
        Write-Host ("  " + (Get-FlgT '驅動：' 'Driver: ') + $drvName + ' v' + $ExpectedDriverVer) -ForegroundColor Green
        Write-Host ("  " + (Get-FlgT '佇列：' 'Queue: ') + $finalName) -ForegroundColor Green
        Write-Host ("  " + (Get-FlgT '連接埠：' 'Port: ') + $portName + ' -> ' + $Ip) -ForegroundColor Green
        Write-Host (Get-FlgT '請在應用程式中選擇此傳真佇列傳送 LAN-Fax。此佇列不會設成預設印表機，也不會送出測試頁。' 'Select this fax queue in the application to send a LAN-Fax. The queue is not set as the default printer, and no test page is sent.') -ForegroundColor Gray
    } finally {
        if (Test-Path -LiteralPath $work) {
            Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

function Install-RicohFaxMock([string]$Ip, [string]$PrinterName) {
    Write-WarnMsg (Get-FlgT '目前不是 Windows，改走模擬流程（驗證下載、解壓與 INF）。' 'This is not Windows; running a mock flow (download, extract, and INF checks).')
    $work = Join-Path ([IO.Path]::GetTempPath()) ('FLG-RicohFax-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $work -Force | Out-Null
    $pkgPath = Join-Path $work $DriverFileName
    $extractDir = Join-Path $work 'extract'
    try {
        Get-RicohFaxDriverPackage -DestPath $pkgPath
        Expand-RicohFaxArchive -ArchivePath $pkgPath -DestDir $extractDir -WorkDir $work
        $infPath = Find-LanFaxInf $extractDir
        $infDriver = Get-LanFaxDriverNameFromInf $infPath
        Write-Ok ((Get-FlgT 'INF OK：' 'INF OK: ') + $infPath)
        Write-Ok ((Get-FlgT '驅動名稱 OK：' 'Driver name OK: ') + $infDriver)
        if ($infDriver -ne $ExpectedDriverName) {
            throw ((Get-FlgT '驅動名稱不符：' 'Driver name mismatch: ') + $infDriver)
        }
        $portName = 'IP_' + $Ip
        Write-Host ('[MOCK] pnputil /add-driver "' + $infPath + '" /install') -ForegroundColor DarkGray
        Write-Host ('[MOCK] Add-PrinterDriver -Name ''' + $infDriver + '''') -ForegroundColor DarkGray
        Write-Host ('[MOCK] Add-PrinterPort -Name ''' + $portName + ''' -PrinterHostAddress ' + $Ip) -ForegroundColor DarkGray
        Write-Host ('[MOCK] Set Standard TCP/IP RAW 9100 + SNMP public') -ForegroundColor DarkGray
        Write-Host ('[MOCK] Add-Printer -Name ''' + $PrinterName + '''') -ForegroundColor DarkGray
        Write-Ok (Get-FlgT 'Linux 模擬流程通過（Windows 安裝步驟未實測）。' 'Linux mock flow passed (Windows install steps were not executed).')
    } finally {
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# --- args ---
$script:ArgIp = ''
$script:ArgName = ''
if ($args -and $args.Count -ge 1 -and (Test-Ipv4Address ([string]$args[0]))) {
    $script:ArgIp = [string]$args[0]
    if ($args.Count -ge 2 -and -not [string]::IsNullOrWhiteSpace([string]$args[1])) {
        $script:ArgName = [string]$args[1]
    }
}

Write-Host ''
Write-Host ('======== ' + (Get-FlgT 'lanyen.de Ricoh 傳真驅動安裝（LAN-Fax）' 'lanyen.de Ricoh fax driver install (LAN-Fax)') + ' ========') -ForegroundColor White
Write-Host (Get-FlgT '輸入事務機 IP｜下載官方 LAN-Fax v15.5.0.0｜建立標準 TCP/IP 連接埠與傳真佇列' 'Enter the MFP IP | Download official LAN-Fax v15.5.0.0 | Create a Standard TCP/IP port and fax queue') -ForegroundColor Gray
Write-Host ''

if ($IsWindowsOs -and -not (Test-Is64BitOs)) {
    Write-ErrMsg (Get-FlgT '此 LAN-Fax 驅動僅支援 64 位元 Windows。' 'This LAN-Fax driver supports 64-bit Windows only.')
    return
}

if ($IsWindowsOs -and -not (Test-Is64BitProcess)) {
    Request-Native64BitProcess @args
    return
}

if ($IsWindowsOs -and -not (Test-IsAdmin)) {
    Request-Elevation @args
    return
}

try {
    $ip = Get-PrinterIpFromArgsOrPrompt
    if (-not $ip) {
        Write-Info ((Get-FlgT '已' 'Cancelled; ') + (Get-FlgExitLabel) + (Get-FlgT '。' '.'))
        return
    }

    if (-not $script:ArgIp) {
        Test-PrinterReachable $ip
    }

    if ($script:ArgName) {
        $printerName = $script:ArgName
    } else {
        $printerName = 'RICOH LAN-Fax Generic (' + $ip + ')'
    }
    Write-Info ((Get-FlgT '傳真佇列名稱：' 'Fax queue name: ') + $printerName)

    if ($IsWindowsOs) {
        Install-RicohFaxWindows -Ip $ip -PrinterName $printerName
    } else {
        Install-RicohFaxMock -Ip $ip -PrinterName $printerName
    }
} catch {
    Write-ErrMsg ((Get-FlgT '安裝失敗：' 'Install failed: ') + $_.Exception.Message)
    if ($_.ScriptStackTrace) { Write-Host $_.ScriptStackTrace -ForegroundColor DarkGray }
}

if ($env:FLG_RICOH_FAX_ELEVATED -eq '1') {
    Write-Host ''
    try { [void](Read-Host (Get-FlgT '按 Enter 關閉此視窗' 'Press Enter to close this window')) } catch {}
}
return
