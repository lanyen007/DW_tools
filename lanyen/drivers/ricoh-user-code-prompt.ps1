# Ricoh user-code step, loaded as UTF-8 by the ASCII bootstraps and prepended
# to the FLGPQT install script. After a Ricoh install it opens the trial
# user-code window. Cancel or close returns to the installer.

function Invoke-RicohUserCodePrompt {
    param([Parameter(Mandatory = $true)][string]$PrinterName)
    if ([string]::IsNullOrWhiteSpace($PrinterName)) { return }
    Write-Host ''
    Write-Host ('安裝完成。接著設定「' + $PrinterName + '」的使用者代碼。取消或關閉視窗即跳過，安裝流程會繼續。') -ForegroundColor Cyan
    try {
        $wc = New-Object Net.WebClient
        $bytes = $wc.DownloadData('https://lanyen.de/drivers/set-ricoh-user-code.ps1?t=' + [DateTime]::Now.Ticks)
        $code = [Text.Encoding]::UTF8.GetString($bytes).TrimStart([char]0xFEFF)
        & ([scriptblock]::Create($code)) -PrinterName $PrinterName
    } catch {
        $msg = '使用者代碼設定沒有開啟：' + $_.Exception.Message
        if (Get-Command Write-WarnMsg -ErrorAction SilentlyContinue) { Write-WarnMsg $msg }
        else { Write-Host $msg -ForegroundColor Yellow }
    }
}

function Invoke-RicohUserCodeAfterInstall {
    param(
        $Driver,
        [string]$PrinterName,
        [switch]$Force
    )
    $ricoh = [bool]$Force
    if (-not $ricoh -and $null -ne $Driver) {
        $ricoh = [string]$Driver.brand -match '^(?i)Ricoh$'
    }
    if (-not $ricoh) { return }
    try {
        Invoke-RicohUserCodePrompt -PrinterName $PrinterName
    } catch {
        $msg = '使用者代碼提示失敗：' + $_.Exception.Message
        if (Get-Command Write-WarnMsg -ErrorAction SilentlyContinue) { Write-WarnMsg $msg }
        else { Write-Host $msg -ForegroundColor Yellow }
    }
}

function Write-FlgUserCodeHookMiss([string]$What) {
    Write-Host ('使用者代碼提示沒有掛上（' + $What + '）。安裝仍會繼續。') -ForegroundColor Yellow
}

function Add-FlgRicohUserCodeHooks {
    param(
        [Parameter(Mandatory = $true)][string]$Script,
        [Parameter(Mandatory = $true)][string]$PromptScript,
        [Parameter(Mandatory = $true)][ValidateSet('ricoh', 'scan', 'auto')][string]$Kind
    )
    $text = $Script
    $elevUrl = 'https://lanyen007.github.io/DW_tools/lanyen/ricoh'
    if ($Kind -eq 'scan') { $elevUrl = 'https://lanyen007.github.io/DW_tools/lanyen/scan' }
    elseif ($Kind -eq 'auto') { $elevUrl = 'https://lanyen007.github.io/DW_tools/lanyen/auto' }
    $newElev = "    `$null = Request-Elevation '$elevUrl' @args"
    if ($Kind -eq 'ricoh') {
        $oldInstall = '        Install-CloudDriverWindows -Driver $driver -Ip $ip -PrinterName $printerName'
        $addInstall = '        if (Get-Command Invoke-RicohUserCodeAfterInstall -ErrorAction SilentlyContinue) { Invoke-RicohUserCodeAfterInstall -Driver $driver -PrinterName $printerName }'
        $jobs = @(
            @{ Name = 'cloud-elevation'; Old = '    $null = Request-Elevation $BootstrapUrl @args'; New = $newElev },
            @{ Name = 'cloud-install'; Old = $oldInstall; New = ($oldInstall + "`n" + $addInstall) }
        )
    } else {
        $oldModel = '            Install-RicohModelDriverPackage -DriverName ([string]$resolved.RicohDriverName) -PackageId ([string]$resolved.RicohPackageId) -Ip $Ip -PrinterName $printerName'
        $addModel = '            if (Get-Command Invoke-RicohUserCodeAfterInstall -ErrorAction SilentlyContinue) { Invoke-RicohUserCodeAfterInstall -PrinterName $printerName -Force }'
        $endCurrent = '    if (-not $SkipAfterMenu -and -not ($Install -and ($resolved.FujiOld -or $resolved.RicohModel -or $resolved.SharpModel))) { Show-AfterMenu $downloaded }'
        $endLegacy = '    if (-not $SkipAfterMenu -and -not ($Install -and ($resolved.FujiOld -or $resolved.RicohModel))) { Show-AfterMenu $downloaded }'
        $oldEnd = $endCurrent
        if ($text.IndexOf($endCurrent) -lt 0 -and $text.IndexOf($endLegacy) -ge 0) { $oldEnd = $endLegacy }
        $addEnd = '    if ($Install -and -not $resolved.RicohModel -and $resolved.Brand -match ''^(?i)Ricoh$'' -and (Get-Command Invoke-RicohUserCodeAfterInstall -ErrorAction SilentlyContinue)) { Invoke-RicohUserCodeAfterInstall -PrinterName $printerName -Force }'
        $jobs = @(
            @{ Name = 'auto-elevation'; Old = '    $null = Request-Elevation ($PagesBase + $boot) @args'; New = $newElev },
            @{ Name = 'ricoh-model'; Old = $oldModel; New = ($oldModel + "`n" + $addModel) },
            @{ Name = 'ricoh-universal'; Old = $oldEnd; New = ($oldEnd + "`n" + $addEnd) }
        )
    }
    foreach ($job in $jobs) {
        $old = [string]$job.Old
        $count = 0
        $start = 0
        while ($true) {
            $i = $text.IndexOf($old, $start)
            if ($i -lt 0) { break }
            $count++
            $start = $i + $old.Length
        }
        if ($count -eq 1) {
            $text = $text.Replace($old, [string]$job.New)
        } else {
            Write-FlgUserCodeHookMiss ([string]$job.Name + ' x' + $count)
        }
    }
    $prompt = $PromptScript
    if ($prompt.Length -gt 0 -and [int][char]$prompt[0] -eq 0xFEFF) { $prompt = $prompt.Substring(1) }
    return ($prompt + "`n" + $text)
}
