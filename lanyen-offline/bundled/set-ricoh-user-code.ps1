# Ricoh printer user-code setup (trial).
# Public entry (ASCII bootstrap, safe for irm | iex):
# irm lanyen.de/ricoh-usercode | iex
# This file is UTF-8. The bootstrap downloads it as bytes and decodes UTF-8,
# so Traditional Chinese stays intact on Windows PowerShell 5.1.
# Printing Defaults needs an administrator. When this is started from a
# normal window it relaunches itself elevated; it does not use a local .bat
# and it does not exit the caller.

function Test-FlgWindowsHost {
 try {
 if ($PSVersionTable.PSEdition -eq 'Core' -and $IsWindows -eq $false) { return $false }
 } catch {}
 try {
 if ($env:OS -and $env:OS -notmatch 'Windows') { return $false }
 } catch {}
 return $true
}

function Test-FlgIsAdmin {
 try {
 $id = [Security.Principal.WindowsIdentity]::GetCurrent()
 $principal = New-Object Security.Principal.WindowsPrincipal($id)
 return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
 } catch {
 return $false
 }
}

function Test-FlgReadyHost {
 $desktop = $false
 try { $desktop = ($PSVersionTable.PSEdition -eq 'Desktop') } catch {}
 if (-not $desktop) {
 try { $desktop = ($PSVersionTable.PSVersion.Major -lt 6) } catch {}
 }
 if (-not $desktop) { return $false }
 $sta = $false
 try { $sta = ([Threading.Thread]::CurrentThread.GetApartmentState() -eq 'STA') } catch {}
 if (-not $sta) { return $false }
 try {
 if ([Environment]::Is64BitOperatingSystem -and -not [Environment]::Is64BitProcess) { return $false }
 } catch {}
 return (Test-FlgIsAdmin)
}

function Get-FlgWindowsPowerShell {
 $exe = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
 try {
 if ([Environment]::Is64BitOperatingSystem -and -not [Environment]::Is64BitProcess) {
 $native = Join-Path $env:SystemRoot 'Sysnative\WindowsPowerShell\v1.0\powershell.exe'
 if (Test-Path -LiteralPath $native) { return $native }
 }
 } catch {}
 if (Test-Path -LiteralPath $exe) { return $exe }
 return 'powershell.exe'
}

function Start-FlgRicohUserCodeRelaunch {
 param([string]$PrinterName = '')
 $exe = Get-FlgWindowsPowerShell
 $url = 'https://lanyen.de/ricoh-usercode?t=' + [DateTime]::Now.Ticks.ToString()
 $nameArg = ''
 if (-not [string]::IsNullOrWhiteSpace($PrinterName)) {
 $safeName = $PrinterName.Replace("'", "''").Replace('"', '')
 $nameArg = " -PrinterName '" + $safeName + "'"
 }
 $cmd = 'try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch {}; $c = (New-Object Net.WebClient).DownloadString(''' + $url + '''); $c = $c.TrimStart([char]0xFEFF); & ([scriptblock]::Create($c)) -FlgRelaunched' + $nameArg
 $arguments = '-NoProfile -Sta -ExecutionPolicy Bypass -Command "' + $cmd + '"'
 $psi = New-Object System.Diagnostics.ProcessStartInfo
 $psi.FileName = $exe
 $psi.Arguments = $arguments
 $psi.UseShellExecute = $true
 if (-not (Test-FlgIsAdmin)) { $psi.Verb = 'RunAs' }
 $proc = [System.Diagnostics.Process]::Start($psi)
 if ($proc) { $proc.WaitForExit() | Out-Null }
}

function Test-FlgRicohPrinter {
 param($Printer)
 $name = [string]$Printer.Name
 $driver = [string]$Printer.DriverName
 if ($name -match 'RICOH|IM C3000' -or $driver -match 'RICOH|IM C3000') { return $true }
 # Cloud Ricoh universal package: queue names are prefixed RICOH, but the
 # primary driver name itself does not contain RICOH.
 if ($driver -eq 'PCL6 Driver for Universal Print') { return $true }
 return $false
}

function Get-FlgRicohPrinterNames {
 $names = @()
 $listed = $false
 if (Get-Command Get-Printer -ErrorAction SilentlyContinue) {
 try {
 $names = @(Get-Printer -ErrorAction Stop | Where-Object { Test-FlgRicohPrinter $_ } | Select-Object -ExpandProperty Name)
 $listed = $true
 } catch {}
 }
 if (-not $listed) {
 try {
 $names = @(Get-CimInstance -ClassName Win32_Printer -ErrorAction Stop | Where-Object { Test-FlgRicohPrinter $_ } | Select-Object -ExpandProperty Name)
 } catch {}
 }
 return @($names | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique)
}

function Show-FlgMsg {
 param([string]$Text, [string]$Title, [string]$Icon)
 try {
 [System.Windows.Forms.MessageBox]::Show($Text, $Title, 'OK', $Icon) | Out-Null
 } catch {
 Write-Host ($Title + '：' + $Text) -ForegroundColor Yellow
 }
}

function Wait-FlgTopWindow {
 param([string]$Pattern, [int]$Retries = 30)
 $root = [System.Windows.Automation.AutomationElement]::RootElement
 for ($i = 0; $i -lt $Retries; $i++) {
 Start-Sleep -Milliseconds 350
 try {
 $wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
 } catch {
 continue
 }
 foreach ($w in $wins) {
 try {
 if ($w.Current.Name -match $Pattern) { return $w }
 } catch {}
 }
 }
 return $null
}

try {
 if (-not ('FlgUserCodeWin32' -as [type])) {
 Add-Type -Name FlgUserCodeWin32 -Namespace FlgUserCode -MemberDefinition @"
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hWnd);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
"@
 }
} catch {}

function Test-FlgRicohUpdPrinter {
 param([string]$Name)
 $driver = ''
 try {
 if (Get-Command Get-Printer -ErrorAction SilentlyContinue) {
 $driver = [string](Get-Printer -Name $Name -ErrorAction Stop).DriverName
 }
 } catch {}
 if ([string]::IsNullOrWhiteSpace($driver)) {
 try {
 $safe = $Name.Replace("'", "''").Replace('\', '\\')
 $row = Get-CimInstance -ClassName Win32_Printer -Filter ("Name='" + $safe + "'") -ErrorAction Stop | Select-Object -First 1
 if ($null -ne $row) { $driver = [string]$row.DriverName }
 } catch {}
 }
 return ($driver -match 'PCL6 Driver for Universal Print|RICOH PCL6 UniversalDriver|Universal|UPD')
}

function Invoke-FlgSetRicohUserCode {
 param(
 [string]$PrinterName = '',
 [switch]$FlgRelaunched
 )
 $relaunched = [bool]$FlgRelaunched
 $preferredPrinter = ''
 if (-not [string]::IsNullOrWhiteSpace($PrinterName)) { $preferredPrinter = $PrinterName.Trim() }

 if (-not (Test-FlgWindowsHost)) {
 Write-Host '這個工具只能在 Windows 上設定 Ricoh 印表機的使用者代碼。' -ForegroundColor Yellow
 return
 }

 if (-not (Test-FlgReadyHost)) {
 if ($relaunched) {
 Write-Host '無法以系統管理員的 Windows PowerShell 5.1 開啟設定視窗。' -ForegroundColor Yellow
 Write-Host '請在「以系統管理員身分執行」的 Windows PowerShell 貼上：' -ForegroundColor Yellow
 Write-Host 'irm lanyen.de/ricoh-usercode | iex'
 return
 }
 if (Test-FlgIsAdmin) {
 Write-Host '改以 Windows PowerShell 視窗開啟設定畫面。過程約數秒，請不要移動滑鼠或敲鍵盤。' -ForegroundColor Cyan
 } else {
 Write-Host '列印預設值需要系統管理員權限。請在接下來的確認視窗按「是」。' -ForegroundColor Cyan
 Write-Host '開始自動操作後約數秒，請不要移動滑鼠或敲鍵盤。' -ForegroundColor Cyan
 }
 try {
 Start-FlgRicohUserCodeRelaunch -PrinterName $preferredPrinter
 } catch {
 Write-Host '沒有取得系統管理員權限，設定已取消。' -ForegroundColor Yellow
 Write-Host '若要再試，請在「以系統管理員身分執行」的 Windows PowerShell 貼上：' -ForegroundColor Yellow
 Write-Host 'irm lanyen.de/ricoh-usercode | iex'
 }
 return
 }

 try {
 Add-Type -AssemblyName System.Windows.Forms
 Add-Type -AssemblyName System.Drawing
 Add-Type -AssemblyName UIAutomationClient
 Add-Type -AssemblyName UIAutomationTypes
 } catch {
 Write-Host ('無法載入視窗元件：' + $_.Exception.Message) -ForegroundColor Red
 return
 }

 $ricohPrinters = @(Get-FlgRicohPrinterNames)
 if (-not [string]::IsNullOrWhiteSpace($preferredPrinter)) {
 $already = $false
 foreach ($existingName in $ricohPrinters) {
 if ([string]$existingName -eq $preferredPrinter) { $already = $true; break }
 }
 if (-not $already) {
 $ricohPrinters = @($preferredPrinter) + @($ricohPrinters)
 }
 }

 $form = New-Object System.Windows.Forms.Form
 $form.Text = 'Ricoh 事務機使用者代碼設定'
 $form.Size = New-Object System.Drawing.Size(390, 270)
 $form.StartPosition = 'CenterScreen'
 $form.FormBorderStyle = 'FixedDialog'
 $form.MaximizeBox = $false
 $form.MinimizeBox = $false
 $form.TopMost = $true
 $form.Font = New-Object System.Drawing.Font('Microsoft JhengHei UI', 9.5)

 $lblPrinter = New-Object System.Windows.Forms.Label
 if ([string]::IsNullOrWhiteSpace($preferredPrinter)) {
 $lblPrinter.Text = '請選擇 Ricoh 印表機：'
 } else {
 $lblPrinter.Text = '剛安裝的 Ricoh 印表機（可改選）：'
 }
 $lblPrinter.Location = New-Object System.Drawing.Point(20, 15)
 $lblPrinter.Size = New-Object System.Drawing.Size(340, 22)
 $form.Controls.Add($lblPrinter)

 $cmbPrinter = New-Object System.Windows.Forms.ComboBox
 $cmbPrinter.Location = New-Object System.Drawing.Point(20, 40)
 $cmbPrinter.Size = New-Object System.Drawing.Size(330, 28)
 $cmbPrinter.DropDownStyle = [System.Windows.Forms.ComboBoxStyle]::DropDownList
 foreach ($pName in $ricohPrinters) {
 [void]$cmbPrinter.Items.Add($pName)
 }
 if ($cmbPrinter.Items.Count -gt 0) {
 $pick = 0
 if (-not [string]::IsNullOrWhiteSpace($preferredPrinter)) {
 for ($n = 0; $n -lt $cmbPrinter.Items.Count; $n++) {
 if ([string]$cmbPrinter.Items[$n] -eq $preferredPrinter) { $pick = $n; break }
 }
 }
 $cmbPrinter.SelectedIndex = $pick
 }
 $form.Controls.Add($cmbPrinter)

 $lblCode = New-Object System.Windows.Forms.Label
 $lblCode.Text = '請輸入使用者代碼（1~8 碼數字）：'
 $lblCode.Location = New-Object System.Drawing.Point(20, 78)
 $lblCode.Size = New-Object System.Drawing.Size(340, 22)
 $form.Controls.Add($lblCode)

 $txtCode = New-Object System.Windows.Forms.TextBox
 $txtCode.Location = New-Object System.Drawing.Point(20, 102)
 $txtCode.Size = New-Object System.Drawing.Size(330, 30)
 $txtCode.MaxLength = 8
 $txtCode.Font = New-Object System.Drawing.Font('Consolas', 14)
 $txtCode.add_KeyPress({
 if (-not [char]::IsDigit($_.KeyChar) -and $_.KeyChar -ne [char]8) { $_.Handled = $true }
 })
 $form.Controls.Add($txtCode)

 $lblWarn = New-Object System.Windows.Forms.Label
 $lblWarn.Text = '※ 按下「確定套用」後，請勿移動滑鼠或敲擊鍵盤（約 3 秒自動完成）。'
 $lblWarn.Location = New-Object System.Drawing.Point(20, 140)
 $lblWarn.Size = New-Object System.Drawing.Size(345, 34)
 $lblWarn.ForeColor = [System.Drawing.Color]::DarkRed
 $form.Controls.Add($lblWarn)

 $okBtn = New-Object System.Windows.Forms.Button
 $okBtn.Text = '確定套用'
 $okBtn.Location = New-Object System.Drawing.Point(175, 182)
 $okBtn.Size = New-Object System.Drawing.Size(85, 32)
 $okBtn.DialogResult = [System.Windows.Forms.DialogResult]::OK
 $form.Controls.Add($okBtn)

 $cancelBtn = New-Object System.Windows.Forms.Button
 $cancelBtn.Text = '取消'
 $cancelBtn.Location = New-Object System.Drawing.Point(265, 182)
 $cancelBtn.Size = New-Object System.Drawing.Size(85, 32)
 $cancelBtn.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
 $form.Controls.Add($cancelBtn)

 $form.AcceptButton = $okBtn
 $form.CancelButton = $cancelBtn
 $form.add_Shown({ $txtCode.Focus() })

 if ($cmbPrinter.Items.Count -eq 0) {
 $form.Dispose()
 Show-FlgMsg '在電腦中找不到任何 Ricoh 印表機，請確認驅動程式是否已安裝。' '找不到印表機' 'Warning'
 return
 }

 $dialog = $form.ShowDialog()
 $targetPrinter = ''
 $targetCode = ''
 if ($dialog -eq [System.Windows.Forms.DialogResult]::OK) {
 if ($null -ne $cmbPrinter.SelectedItem) { $targetPrinter = $cmbPrinter.SelectedItem.ToString().Trim().Replace('"', '') }
 $targetCode = $txtCode.Text.Trim()
 }
 $form.Dispose()
 if ($dialog -ne [System.Windows.Forms.DialogResult]::OK) { return }

 if ([string]::IsNullOrWhiteSpace($targetPrinter) -or $targetCode -notmatch '^\d{1,8}$') {
 Show-FlgMsg '請選擇一台 Ricoh 印表機，並輸入 1 到 8 碼的純數字代碼！' '輸入錯誤' 'Error'
 return
 }

 $savedClip = $null
 $restoreClip = $false
 try {
 $savedClip = Get-Clipboard -Raw -ErrorAction Stop
 if ($null -eq $savedClip -or $savedClip -is [string]) { $restoreClip = $true }
 } catch {}

 $applied = $false
 $keepClip = $false
 $isUpd = Test-FlgRicohUpdPrinter -Name $targetPrinter
 try {
 Set-Clipboard -Value $targetCode

 Start-Process 'rundll32.exe' -ArgumentList ('printui.dll,PrintUIEntry /p /n "' + $targetPrinter + '"')
 $propWin = Wait-FlgTopWindow -Pattern '內容|Properties'
 if ($null -eq $propWin) {
 if ($isUpd) {
 $keepClip = $true
 Show-FlgMsg ('無法開啟「印表機內容」視窗，請確認印表機狀態。' + "\`r\`n" + '請手動設定：印表機內容 → 進階 → 列印預設值 → 使用者代碼設定... → 貼上使用者代碼 → 按 Tab 到「確定」 → 按 Tab 20 次到「套用」 → 按 Shift+Tab 兩次到「確定」關閉視窗。使用者代碼仍在剪貼簿中。') '請手動設定' 'Warning'
 } else {
 Show-FlgMsg '無法開啟「印表機內容」視窗，請確認印表機狀態。' '執行錯誤' 'Error'
 }
 return
 }

 try { $propWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 350
 $tabCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
 try {
 $tabs = $propWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $tabCond)
 } catch {
 $tabs = @()
 }
 foreach ($t in $tabs) {
 try {
 if ($t.Current.Name -match '進階|Advanced') {
 $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
 Start-Sleep -Milliseconds 400
 break
 }
 } catch {}
 }

 [System.Windows.Forms.SendKeys]::SendWait('%f')
 $defWin = Wait-FlgTopWindow -Pattern '列印預設值|Printing Defaults'
 if ($null -eq $defWin) {
 if ($isUpd) {
 $keepClip = $true
 Show-FlgMsg ('無法開啟「列印預設值」，請確認是否以系統管理員身分執行。若印表機內容視窗還開著，請自行關閉。' + "\`r\`n" + '請手動設定：印表機內容 → 進階 → 列印預設值 → 使用者代碼設定... → 貼上使用者代碼 → 按 Tab 到「確定」 → 按 Tab 20 次到「套用」 → 按 Shift+Tab 兩次到「確定」關閉視窗。使用者代碼仍在剪貼簿中。') '請手動設定' 'Warning'
 } else {
 Show-FlgMsg '無法開啟「列印預設值」，請確認是否以系統管理員身分執行。若印表機內容視窗還開著，請自行關閉。' '權限不足' 'Error'
 }
 return
 }

 try { $defWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 350

 if ($isUpd) {
 # RICOH PCL6 Driver for Universal Print: 列印預設值 → 使用者代碼設定... → 貼上 → 確定 → 套用 → 確定
 $updManual = '請手動設定：印表機內容 → 進階 → 列印預設值 → 使用者代碼設定... → 貼上使用者代碼 → 按 Tab 到「確定」 → 按 Tab 20 次到「套用」 → 按 Shift+Tab 兩次到「確定」關閉視窗。使用者代碼仍在剪貼簿中。'
 $updBtn = $null
 for ($try = 0; $try -lt 2 -and $null -eq $updBtn; $try++) {
 if ($try -eq 1) {
 try {
 $basicTabs = $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $tabCond)
 } catch {
 $basicTabs = @()
 }
 foreach ($t in $basicTabs) {
 try {
 if ($t.Current.Name -match '^基本$|^Basic$') {
 $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
 Start-Sleep -Milliseconds 450
 break
 }
 } catch {}
 }
 }
 try {
 $defElements = $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
 } catch {
 $defElements = @()
 }
 foreach ($el in $defElements) {
 try {
 if ($el.Current.Name -match '使用者代碼設定|User Code Setting' -and -not $el.Current.IsOffscreen) {
 $updBtn = $el
 break
 }
 } catch {}
 }
 }
 $codeWin = $null
 if ($null -ne $updBtn) {
 try {
 $updBtn.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
 } catch {
 try {
 $updBtn.SetFocus()
 [System.Windows.Forms.SendKeys]::SendWait(' ')
 } catch {}
 }
 $codeWin = Wait-FlgTopWindow -Pattern '使用者代碼設定|User Code Setting' -Retries 20
 if ($null -eq $codeWin) {
 # The popup can be a child window of 列印預設值 instead of a top-level window.
 try {
 $winCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Window)
 foreach ($w in $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $winCond)) {
 try {
 if ($w.Current.Name -match '使用者代碼設定|User Code Setting') { $codeWin = $w; break }
 } catch {}
 }
 } catch {}
 }
 }
 if ($null -eq $codeWin) {
 $keepClip = $true
 Show-FlgMsg ('無法自動開啟「使用者代碼設定」。' + "\`r\`n" + $updManual) '請手動設定' 'Warning'
 return
 }

 # Make sure the popup is the foreground window before any keys are sent.
 $codeHwnd = [IntPtr]::Zero
 try { $codeHwnd = [IntPtr]$codeWin.Current.NativeWindowHandle } catch {}
 for ($i = 0; $i -lt 10; $i++) {
 try { $codeWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 200
 if ($codeHwnd -eq [IntPtr]::Zero) { break }
 try {
 if ([FlgUserCode.FlgUserCodeWin32]::GetForegroundWindow() -eq $codeHwnd) { break }
 } catch { break }
 }
 Start-Sleep -Milliseconds 300

 # The popup opens with focus in the user-code edit box, so do not press Tab before pasting.
 $editBox = $null
 try {
 $editCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Edit)
 foreach ($e in $codeWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $editCond)) {
 try {
 if (-not $e.Current.IsOffscreen -and $e.Current.IsEnabled) { $editBox = $e; break }
 } catch {}
 }
 } catch {}

 $codeEntered = $false
 if ($null -ne $editBox) {
 try {
 $vp = $editBox.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
 if (-not $vp.Current.IsReadOnly) {
 $vp.SetValue($targetCode)
 Start-Sleep -Milliseconds 250
 if ([string]$vp.Current.Value -eq $targetCode) { $codeEntered = $true }
 }
 } catch {}
 }
 if (-not $codeEntered) {
 try { Set-Clipboard -Value $targetCode } catch {}
 if ($null -ne $editBox) {
 try { $editBox.SetFocus() } catch {}
 } else {
 try { $codeWin.SetFocus() } catch {}
 }
 Start-Sleep -Milliseconds 250
 [System.Windows.Forms.SendKeys]::SendWait('^a')
 Start-Sleep -Milliseconds 150
 [System.Windows.Forms.SendKeys]::SendWait('^v')
 Start-Sleep -Milliseconds 350
 if ($null -ne $editBox) {
 try {
 $vp = $editBox.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
 if ([string]$vp.Current.Value -eq $targetCode) { $codeEntered = $true }
 } catch {
 # Value cannot be read back (for example a password-style box); trust the paste.
 $codeEntered = $true
 }
 } else {
 $codeEntered = $true
 }
 }
 if (-not $codeEntered -and $null -ne $editBox) {
 # Last resort: type the digits.
 try { $editBox.SetFocus() } catch {}
 Start-Sleep -Milliseconds 200
 [System.Windows.Forms.SendKeys]::SendWait('^a')
 Start-Sleep -Milliseconds 150
 [System.Windows.Forms.SendKeys]::SendWait($targetCode)
 Start-Sleep -Milliseconds 350
 try {
 $vp = $editBox.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
 if ([string]$vp.Current.Value -eq $targetCode) { $codeEntered = $true }
 } catch {}
 }
 if (-not $codeEntered) {
 $keepClip = $true
 Show-FlgMsg ('使用者代碼沒有填入「使用者代碼設定」。' + "\`r\`n" + $updManual) '請手動設定' 'Warning'
 return
 }

 # 確定 in the popup: UIA button, otherwise Tab once then Enter (as observed on the test PC).
 $okBtn = $null
 try {
 $btnCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
 foreach ($b in $codeWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $btnCond)) {
 try {
 if (($b.Current.Name -replace '&', '') -match '^確定|^OK') { $okBtn = $b; break }
 } catch {}
 }
 } catch {}
 $okDone = $false
 if ($null -ne $okBtn) {
 try {
 $okBtn.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
 $okDone = $true
 } catch {}
 }
 if (-not $okDone) {
 try { $codeWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 200
 if ($null -ne $editBox) { try { $editBox.SetFocus() } catch {} }
 Start-Sleep -Milliseconds 150
 [System.Windows.Forms.SendKeys]::SendWait('{TAB}')
 Start-Sleep -Milliseconds 200
 [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
 }
 $popupClosed = $false
 for ($i = 0; $i -lt 15; $i++) {
 Start-Sleep -Milliseconds 250
 $stillOpen = $false
 try {
 if ($codeHwnd -ne [IntPtr]::Zero) {
 $stillOpen = [FlgUserCode.FlgUserCodeWin32]::IsWindow($codeHwnd) -and [FlgUserCode.FlgUserCodeWin32]::IsWindowVisible($codeHwnd)
 } else {
 $null = $codeWin.Current.Name
 $stillOpen = $true
 }
 } catch { $stillOpen = $false }
 if (-not $stillOpen) { $popupClosed = $true; break }
 }
 if (-not $popupClosed) {
 $keepClip = $true
 Show-FlgMsg ('「使用者代碼設定」視窗沒有關閉。' + "\`r\`n" + $updManual) '請手動設定' 'Warning'
 return
 }
 Start-Sleep -Milliseconds 300

 # 套用 in 列印預設值: UIA button, otherwise Tab 20 times then Space.
 try { $defWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 300
 $applyBtn = $null
 try {
 $btnCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
 foreach ($b in $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $btnCond)) {
 try {
 if (($b.Current.Name -replace '&', '') -match '^套用|^Apply') { $applyBtn = $b; break }
 } catch {}
 }
 } catch {}
 $applyDone = $false
 if ($null -ne $applyBtn) {
 try {
 $applyBtn.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
 $applyDone = $true
 } catch {}
 }
 if (-not $applyDone) {
 try { $defWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 250
 for ($i = 0; $i -lt 20; $i++) {
 [System.Windows.Forms.SendKeys]::SendWait('{TAB}')
 Start-Sleep -Milliseconds 80
 }
 [System.Windows.Forms.SendKeys]::SendWait(' ')
 }
 Start-Sleep -Milliseconds 600

 # 確定 closes 列印預設值: UIA button, otherwise Shift+Tab twice then Enter.
 $defOk = $null
 try {
 $btnCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
 foreach ($b in $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $btnCond)) {
 try {
 if (($b.Current.Name -replace '&', '') -match '^確定|^OK') { $defOk = $b; break }
 } catch {}
 }
 } catch {}
 $defClosed = $false
 if ($null -ne $defOk) {
 try {
 $defOk.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
 $defClosed = $true
 } catch {}
 }
 if (-not $defClosed) {
 try { $defWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 250
 for ($i = 0; $i -lt 2; $i++) {
 [System.Windows.Forms.SendKeys]::SendWait('+{TAB}')
 Start-Sleep -Milliseconds 120
 }
 [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
 }
 Start-Sleep -Milliseconds 500

 # Close 印表機內容: UIA 確定, otherwise Enter.
 try { $propWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 250
 $propOk = $null
 try {
 $btnCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
 foreach ($b in $propWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $btnCond)) {
 try {
 if (($b.Current.Name -replace '&', '') -match '^確定|^OK') { $propOk = $b; break }
 } catch {}
 }
 } catch {}
 $propClosed = $false
 if ($null -ne $propOk) {
 try {
 $propOk.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
 $propClosed = $true
 } catch {}
 }
 if (-not $propClosed) {
 [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
 }
 $applied = $true
 return
 }
 try {
 $defTabs = $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, $tabCond)
 } catch {
 $defTabs = @()
 }
 foreach ($t in $defTabs) {
 try {
 if ($t.Current.Name -match '細節設定|Detailed Settings') {
 $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
 Start-Sleep -Milliseconds 450
 break
 }
 } catch {}
 }

 $jobSetupFound = $false
 try {
 $allElements = $defWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
 } catch {
 $allElements = @()
 }
 foreach ($el in $allElements) {
 try {
 if ($el.Current.Name -match '^工作設定$|^Job Setup$') {
 $el.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
 $el.SetFocus()
 $jobSetupFound = $true
 Start-Sleep -Milliseconds 350
 break
 }
 } catch {}
 }

 if (-not $jobSetupFound) {
 [System.Windows.Forms.SendKeys]::SendWait('{TAB}')
 Start-Sleep -Milliseconds 250
 [System.Windows.Forms.SendKeys]::SendWait('{UP}')
 Start-Sleep -Milliseconds 300
 }

 for ($i = 0; $i -lt 6; $i++) {
 [System.Windows.Forms.SendKeys]::SendWait('{TAB}')
 Start-Sleep -Milliseconds 150
 }

 [System.Windows.Forms.SendKeys]::SendWait('^a')
 Start-Sleep -Milliseconds 150
 [System.Windows.Forms.SendKeys]::SendWait('^v')
 Start-Sleep -Milliseconds 250
 [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')

 Start-Sleep -Milliseconds 450
 try { $propWin.SetFocus() } catch {}
 Start-Sleep -Milliseconds 250
 [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
 $applied = $true
 } catch {
 Show-FlgMsg ('設定過程發生錯誤：' + $_.Exception.Message) '執行錯誤' 'Error'
 } finally {
 if ($restoreClip -and -not $keepClip) {
 try {
 if ($null -eq $savedClip) {
 Set-Clipboard -Value ''
 } else {
 Set-Clipboard -Value $savedClip
 }
 } catch {}
 }
 }

 if ($applied) {
 Show-FlgMsg ('已成功將使用者代碼【 ' + $targetCode + ' 】套用至「' + $targetPrinter + '」！') '設定完成' 'Information'
 }
}

Invoke-FlgSetRicohUserCode @args
