try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch {}
try {
    $__flgHit = [Net.HttpWebRequest]::Create('https://abacus.jasoncameron.dev/hit/lanyen-de/menu')
    $__flgHit.Method = 'GET'
    $__flgHit.Timeout = 2000
    $__flgHit.ReadWriteTimeout = 2000
    $__flgHit.KeepAlive = $false
    $__flgHitResp = $__flgHit.GetResponse()
    $__flgHitResp.Close()
} catch {}
function Get-FlgUiIsZh {
    try {
        $n = [string](Get-UICulture).Name
        if ([string]::IsNullOrWhiteSpace($n)) {$n = [string](Get-Culture).Name }
        if ([string]::IsNullOrWhiteSpace($n)) {$n = [string][CultureInfo]::CurrentUICulture.Name }
        return ($n -match '^(?i)zh')
    } catch {
        try { return ([string](Get-Culture).Name -match '^(?i)zh') } catch { return $true }
    }
}
$script:FlgIsZh = Get-FlgUiIsZh
function Get-FlgT([string]$Zh, [string]$En) {
    if ($script:FlgIsZh) { return $Zh } else { return $En }
}
$flgB = 'https://lanyen007.github.io/FLGPQT/'
$flgCloud = @(
    @{ Group = (Get-FlgT '雲端安裝' 'Cloud install'); Name = (Get-FlgT '雲端安裝 Ricoh 驅動（輸入 IP 自動建立）' 'Cloud install Ricoh driver (enter IP)'); Url = 'https://lanyen007.github.io/DW_tools/lanyen/ricoh' },
    @{ Name = (Get-FlgT '雲端安裝 Ricoh 傳真驅動（輸入 IP 自動建立）' 'Cloud install Ricoh fax driver (enter IP)'); Url = 'https://lanyen007.github.io/DW_tools/lanyen/ricoh-fax' },
    @{ Name = (Get-FlgT '雲端安裝 FUJIFILM／全錄 驅動' 'Cloud install FUJIFILM / Xerox driver'); Url = $flgB + 'drivers/cloud-fuji.ps1' },
    @{ Name = (Get-FlgT '雲端安裝 Sharp 驅動' 'Cloud install Sharp driver'); Url = $flgB + 'drivers/cloud-sharp.ps1' },
    @{ Name = (Get-FlgT '雲端安裝 Canon 驅動' 'Cloud install Canon driver'); Url = $flgB + 'drivers/cloud-canon.ps1' },
    @{ Name = (Get-FlgT '雲端安裝 美樂達／KONICA MINOLTA 驅動' 'Cloud install Konica Minolta driver'); Url = $flgB + 'drivers/cloud-konica.ps1' }
)
$flgDl = @(
    @{ Group = (Get-FlgT '驅動程式下載' 'Driver download'); Name = (Get-FlgT 'Ricoh 驅動程式下載' 'Ricoh driver download'); Url = $flgB + 'drivers/ricoh.ps1' },
    @{ Name = (Get-FlgT 'FUJIFILM／全錄 驅動程式下載' 'FUJIFILM / Xerox driver download'); Url = $flgB + 'drivers/fuji.ps1' },
    @{ Name = (Get-FlgT 'Sharp 驅動程式下載' 'Sharp driver download'); Url = $flgB + 'drivers/sharp.ps1' },
    @{ Name = (Get-FlgT '舊版 FUJI 驅動（IV／V／DocuCentre／DocuPrint）' 'Legacy FUJI drivers (IV / V / DocuCentre / DocuPrint)'); Url = $flgB + 'drivers/fuji-old.ps1' }
)
$flgScan = @(
    @{ Group = (Get-FlgT '掃描' 'Scanning'); Name = (Get-FlgT '掃描到資料夾（視窗／三廠牌）' 'Scan to folder (GUI / 3 brands)'); Url = $flgB + 'drivers/scan2folder.ps1' },
    @{ Name = (Get-FlgT '簡易 FTP 伺服器' 'Simple FTP server'); Url = $flgB + 'drivers/ftp.ps1' },
    @{ Name = (Get-FlgT '快速建立 SMB 共用資料夾' 'Quick SMB shared folder'); Url = $flgB + 'drivers/smb.ps1' }
)
$flgBox = @(
    @{ Name = (Get-FlgT 'PQT、可自動更新的計數下載（原安裝程式）' 'PQT and the auto-updating counter (original installer)'); Url = $flgB + 'install.ps1' },
    @{ Name = (Get-FlgT 'RICOH使用者計數下載 新版（支援 HTTPS）' 'New RICOH user counter download (HTTPS)'); Url = 'https://lanyen.de/usercounter-v2' },
    @{ Name = (Get-FlgT '舊版' 'Old version'); Url = 'https://lanyen.de/usercounter-v1' }
)
$flgCounter = @(
    @{ Name = (Get-FlgT '新版（支援 HTTPS）' 'New version (HTTPS)'); Url = 'https://lanyen.de/usercounter-v2' },
    @{ Name = (Get-FlgT '舊版' 'Old version'); Url = 'https://lanyen.de/usercounter-v1' },
    @{ Name = (Get-FlgT '可自動更新版' 'Auto-updating version'); Url = $flgB + 'install.ps1'; Arg = 'RICOH使用者計數下載' }
)
$flgBoxMerged = @(
    @{ Group = (Get-FlgT '計數與工具' 'Counters and tools'); Name = (Get-FlgT 'RICOH使用者計數下載' 'RICOH user counter download'); Sub = $flgCounter }
)
$flgTools = @(
    @{ Name = (Get-FlgT '常用工具下載' 'Common tools'); Url = $flgB + 'drivers/tools.ps1' }
)
$flgItems = @(
    @{ Group = (Get-FlgT '驅動安裝' 'Driver install'); Name = (Get-FlgT '自動驅動安裝（區網掃描／SNMP）' 'Auto driver install (LAN scan / SNMP)'); Url = 'https://lanyen007.github.io/DW_tools/lanyen/scan' },
    @{ Name = (Get-FlgT '雲端安裝 Ricoh 傳真驅動（輸入 IP 自動建立）' 'Cloud install Ricoh LAN-Fax driver (enter IP)'); Url = 'https://lanyen007.github.io/DW_tools/lanyen/ricoh-fax' },
    @{ Name = (Get-FlgT '雲端影印機安裝／驅動程式下載' 'Cloud copier install / Driver download'); Sub = @($flgCloud + $flgDl) },
    @{ Group = (Get-FlgT '工具與設定' 'Tools and settings'); Name = (Get-FlgT '掃描到電腦／檔案箱小工具／常用工具下載' 'Scan to PC / File box tools / Common tools'); Sub = @($flgScan + $flgBoxMerged + $flgTools) },
    @{ Name = (Get-FlgT '重灌後常用軟體（可勾選安裝）' 'Post-reinstall apps (pick and install)'); Url = $flgB + 'drivers/pc.ps1' },
    @{ Name = (Get-FlgT 'Ricoh 事務機使用者代碼設定（試用）' 'Ricoh MFP user code (trial)'); Url = 'https://lanyen.de/ricoh-usercode' }
)
# Hidden menu: only reachable by typing 007 at the main menu prompt (never listed)
$script:FlgHiddenTitle = (Get-FlgT 'RICOH 通訊錄' 'RICOH address book')
$script:FlgHidden = @(
    @{ Name = (Get-FlgT '新增使用者代碼' 'Add user code'); Url = $flgB + 'drivers/ricoh-usercode.ps1' },
    @{ Name = (Get-FlgT '新增使用者 EMAIL' 'Add user email'); Url = $flgB + 'drivers/ricoh-email.ps1' },
    @{ Name = (Get-FlgT 'RICOH使用者計數下載 新版（支援 HTTPS）' 'New RICOH user counter download (HTTPS)'); Url = 'https://lanyen.de/usercounter-v2' },
    @{ Name = (Get-FlgT '舊版' 'Old version'); Url = 'https://lanyen.de/usercounter-v1' },
    @{ Name = (Get-FlgT 'PQT（影印機計數器／排程抄表）' 'PQT (copier counter / scheduled meter reading)'); Url = $flgB + 'install.ps1'; Arg = 'PQT' }
)
function Get-FlgWidth([string]$s) {
    $w = 0
    foreach ($ch in $s.ToCharArray()) {
        $c = [int]$ch
        if (($c -ge 0x1100 -and $c -le 0x115F) -or ($c -ge 0x2E80 -and $c -le 0xA4CF) -or ($c -ge 0xAC00 -and $c -le 0xD7A3) -or ($c -ge 0xF900 -and $c -le 0xFAFF) -or ($c -ge 0xFE30 -and $c -le 0xFE4F) -or ($c -ge 0xFF00 -and $c -le 0xFF60) -or ($c -ge 0xFFE0 -and $c -le 0xFFE6)) { $w += 2 } else { $w += 1 }
    }
    return $w
}
function Write-FlgBanner([string]$title, [string]$corner) {
    $inner = 44
    $blank = $corner + ('=' * (46 - 2 * (Get-FlgWidth $corner))) + $corner
    $side = '=' + (' ' * $inner) + '='
    $pad = $inner - (Get-FlgWidth $title)
    $left = [int][math]::Floor($pad / 2)
    $mid = '=' + (' ' * $left) + $title + (' ' * ($pad - $left)) + '='
    Write-Host $blank -ForegroundColor Cyan
    Write-Host $side -ForegroundColor Cyan
    Write-Host $side -ForegroundColor Cyan
    Write-Host $mid -ForegroundColor Cyan
    Write-Host $side -ForegroundColor Cyan
    Write-Host $side -ForegroundColor Cyan
    Write-Host $blank -ForegroundColor Cyan
}
function Get-FlgNum([int]$n, [bool]$wide) {
    if ($wide) { return ('[{0,2}]' -f $n) }
    return ('[{0}]' -f $n)
}
function Invoke-FlgPick($items,$title, $exitText) {$isMain = [object]::ReferenceEquals($items,$flgItems)
    while ($true) {
        Write-Host ''
        if ($isMain) {
            Write-FlgBanner $title (Get-FlgT '口' '+')
        } else {
            Write-Host ('========== ' + $title + ' ==========') -ForegroundColor Cyan
        }
        $flgWide = ($items.Count -ge 10)
        for ($i = 0; $i -lt $items.Count; $i++) {
            if ($items[$i].Group) {
                if ($i -gt 0) { Write-Host '' }
                Write-Host ('  ' + $items[$i].Group) -ForegroundColor Green
            }
            Write-Host '    ' -NoNewline
            Write-Host (Get-FlgNum ($i + 1) $flgWide) -ForegroundColor Yellow -NoNewline
            Write-Host (' ' + $items[$i].Name) -ForegroundColor White
        }
        Write-Host ''
        Write-Host ('-' * 46) -ForegroundColor Gray
        Write-Host ('    ' + (Get-FlgNum 0 $flgWide) + ' ' + $exitText) -ForegroundColor Gray
        Write-Host ''
        $c = (Read-Host (Get-FlgT '請輸入編號' 'Enter number')).Trim()
        if ($c -eq '0' -or $c -eq '') { return $null }
        if ($c -eq '007' -and $isMain) { return @{ Name = $script:FlgHiddenTitle; Sub = $script:FlgHidden } }   # hidden entry, not listed
        $n = 0
        if (-not [int]::TryParse($c, [ref]$n) -or $n -lt 1 -or $n -gt $items.Count) { Write-Host (Get-FlgT '無效的編號。' 'Invalid number.') -ForegroundColor Yellow; continue }
        return $items[$n - 1]
    }
}
function Invoke-FlgRunUrl([string]$Url, [string]$ToolArg = '') {
    if ([string]::IsNullOrWhiteSpace($Url)) { return }
    try {
        $flgWc = New-Object Net.WebClient
        $flgCode = [Text.Encoding]::UTF8.GetString($flgWc.DownloadData($Url + '?t=' + [DateTime]::Now.Ticks))
        $flgCode = $flgCode.TrimStart([char]0xFEFF)
        if ([string]::IsNullOrEmpty($ToolArg)) {
            & ([scriptblock]::Create($flgCode))
        } else {
            & ([scriptblock]::Create($flgCode)) $ToolArg
        }
    } catch {
        Write-Host ((Get-FlgT '執行失敗：' 'Failed: ') + $_.Exception.Message) -ForegroundColor Red
    }
}
$env:FLG_FROM_MENU = '1'
try {
    while ($true) {
        $flgSel = Invoke-FlgPick $flgItems (Get-FlgT 'lanyen.de 工具箱' 'lanyen.de Toolkit') (Get-FlgT '離開' 'Exit')
        if ($null -eq $flgSel) { Write-Host (Get-FlgT '已離開。' 'Exited.') ; break }
        if ($flgSel.Open) {
            try {
                Start-Process ([string]$flgSel.Open)
            } catch {
                Write-Host ((Get-FlgT '執行失敗：' 'Failed: ') + $_.Exception.Message) -ForegroundColor Red
            }
            continue
        }
        if ($flgSel.Sub) {
            while ($true) {$flgSub = Invoke-FlgPick $flgSel.Sub ([string]$flgSel.Name) (Get-FlgT '回到上一頁' 'Back')
                if ($null -eq $flgSub) { break }
                if ($flgSub.Sub) {
                    while ($true) {$flgSub2 = Invoke-FlgPick $flgSub.Sub ([string]$flgSub.Name) (Get-FlgT '回到上一頁' 'Back')
                        if ($null -eq $flgSub2) { break }
                        Invoke-FlgRunUrl ([string]$flgSub2.Url) ([string]$flgSub2.Arg)
                    }
                    continue
                }
                Invoke-FlgRunUrl ([string]$flgSub.Url) ([string]$flgSub.Arg)
            }
            continue
        }
        Invoke-FlgRunUrl ([string]$flgSel.Url) ([string]$flgSel.Arg)
    }
} finally {
    Remove-Item Env:\FLG_FROM_MENU -ErrorAction SilentlyContinue
}
return
