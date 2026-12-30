# Run as admin, and again after an update here. Installs the kbve-machine task: one check a minute, as SYSTEM.
# Asks for the Vibeshine admin login once, to mint a token that can only list browser streams; -KeepToken skips that.
param([switch]$KeepToken)
$ErrorActionPreference = 'Stop'
$pwsh = 'C:\Program Files\PowerShell\7\pwsh.exe'
# Not ProgramData: a SYSTEM task must run only what an administrator can write.
$dir = 'C:\Program Files\kbve\machine'
$token = Join-Path $dir 'token'
$base = 'https://localhost:47990'

New-Item -ItemType Directory -Force $dir | Out-Null

if (-not ($KeepToken -and (Test-Path $token))) {
    $common = @{ SkipCertificateCheck = $true; Headers = @{ Accept = 'application/json'; Origin = $base; Referer = "$base/" } }
    $null = Invoke-RestMethod "$base/api/auth/status" -SessionVariable sess @common
    $csrf = { $common.Headers['X-CSRF-Token'] = (Invoke-RestMethod "$base/api/csrf-token" -WebSession $sess @common).csrf_token }
    & $csrf
    $user = Read-Host 'Vibeshine admin username'
    $pw = [Net.NetworkCredential]::new('', (Read-Host -AsSecureString 'Vibeshine admin password (hidden)')).Password
    $body = @{ username = $user; password = $pw; remember_me = $false } | ConvertTo-Json
    Remove-Variable pw
    $null = Invoke-RestMethod "$base/api/auth/login" -Method Post -WebSession $sess -Body $body -ContentType 'application/json' @common
    Remove-Variable body
    try {
        & $csrf
        $scope = @{ scopes = @(@{ path = '/api/webrtc/sessions'; methods = @('GET') }) } | ConvertTo-Json -Depth 5
        $minted = (Invoke-RestMethod "$base/api/token" -Method Post -WebSession $sess -Body $scope -ContentType 'application/json' @common).token
        if (-not $minted) { throw 'Vibeshine minted no token' }
        # Locked down while empty, then filled.
        Set-Content $token '' -NoNewline
        icacls $token /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F' | Out-Null
        if ($LASTEXITCODE) { throw "icacls exit $LASTEXITCODE" }
        Set-Content $token $minted -NoNewline
        Remove-Variable minted
        'OK    token saved, readable by SYSTEM and administrators'
    } finally {
        try { $null = Invoke-RestMethod "$base/api/auth/logout" -Method Post -WebSession $sess @common } catch {}
    }
}

foreach ($f in 'decide.ps1', 'watch.ps1') { Copy-Item (Join-Path $PSScriptRoot $f) $dir -Force }
"OK    scripts in $dir"

# Windows' own recovery, for a crash between two checks.
sc.exe failure SunshineService reset= 3600 actions= restart/60000/restart/60000/restart/60000 | Out-Null
if ($LASTEXITCODE) { throw "sc.exe exit $LASTEXITCODE" }
'OK    SunshineService restarts a minute after a crash'

$action = New-ScheduledTaskAction -Execute $pwsh -Argument "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$dir\watch.ps1`""
$trigger = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 1)
$who = New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount -RunLevel Highest
# Priority 4, or a build starves the check.
$settings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -ExecutionTimeLimit (New-TimeSpan -Minutes 3) -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4
Register-ScheduledTask -TaskName 'kbve-machine' -Action $action -Trigger $trigger -Principal $who -Settings $settings -Force | Out-Null

$before = Get-Date
Start-ScheduledTask -TaskName 'kbve-machine'
$status = Join-Path $dir 'status.json'
foreach ($i in 1..40) {
    Start-Sleep 1
    if ((Get-Item $status -ErrorAction SilentlyContinue).LastWriteTime -gt $before) { 'OK    first check:'; Get-Content $status; exit 0 }
}
throw 'the task wrote no status in 40 seconds; see Task Scheduler, kbve-machine'
