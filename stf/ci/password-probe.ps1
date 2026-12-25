$ErrorActionPreference = 'Stop'
$exe = $env:STF_EXE
Write-Host 'NET_ACCOUNTS'
net accounts
$cfg = Join-Path $env:RUNNER_TEMP 'stf-policy-probe.inf'
secedit /export /cfg $cfg | Out-Null
Write-Host 'POLICY'
Select-String -LiteralPath $cfg -Pattern 'PasswordComplexity|MinimumPasswordLength|PasswordHistorySize' | ForEach-Object { $_.Line }

function Probe([string]$Label, [string]$User, [string]$Password) {
  $out = & $exe --probe-password $User --password $Password 2>&1 | Out-String
  Write-Host "$Label user=$User exit=$LASTEXITCODE $out"
}

# Comparison cases. Passwords are test data and are not written into the app settings.
Probe 'SHORT_UNRELATED' 'ProbeShort' 'BlueRiver#9'
Probe 'LONG_UNRELATED' 'ProbeLong' 'BlueRiver#2026Long'
Probe 'CONTAINS_ACCOUNT' 'Scan.Office' 'OfficeScan#2026Long'
Probe 'DEFAULT_NAME' 'scanner' 'scanner1234'
Write-Host 'PASSWORD_PROBE_DONE'
