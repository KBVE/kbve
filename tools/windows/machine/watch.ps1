# One check of this machine, run each minute as SYSTEM by the kbve-machine task: writes status.json, and restarts Vibeshine when decide.ps1 says so.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'decide.ps1')
$stateFile = Join-Path $PSScriptRoot 'state.json'
$statusFile = Join-Path $PSScriptRoot 'status.json'
$log = Join-Path $PSScriptRoot 'watch.log'
$minFreeGb = 40

function Write-Log($m) { "$(Get-Date -Format s)  $m" | Add-Content $log }
function Save($value, $path) {
    $value | ConvertTo-Json -Depth 5 | Set-Content "$path.new" -Encoding utf8NoBOM
    Move-Item "$path.new" $path -Force
}

$info = $null
try { $info = Read-ServerInfo (Invoke-WebRequest 'http://localhost:47989/serverinfo' -TimeoutSec 8).Content } catch {}

$viewers = $null
try {
    $token = (Get-Content (Join-Path $PSScriptRoot 'token') -Raw).Trim()
    $r = Invoke-RestMethod 'https://localhost:47990/api/webrtc/sessions' -SkipCertificateCheck -TimeoutSec 8 -Headers @{ Authorization = "Bearer $token" }
    # An answer without the list is not an empty list.
    if ($r.PSObject.Properties['sessions']) { $viewers = @($r.sessions).Count }
} catch {}

$procs = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name)
# The runner's listener idles between jobs; each job runs in its own Runner.Worker.
$ci = [bool]($procs | Where-Object Name -EQ 'Runner.Worker.exe')
$steam = Get-ChildItem Registry::HKEY_USERS -ErrorAction SilentlyContinue | ForEach-Object {
    (Get-ItemProperty "Registry::$($_.Name)\Software\Valve\Steam" -Name RunningAppID -ErrorAction SilentlyContinue).RunningAppID
} | Where-Object { $_ }
$game = [bool]($steam -or ($procs | Where-Object Name -EQ 'Wow.exe'))
$freeGb = [Math]::Floor((Get-PSDrive C).Free / 1GB)

$state = New-WatchState
if (Test-Path $stateFile) { try { $state = Get-Content $stateFile -Raw | ConvertFrom-Json } catch { Write-Log 'state unread; starting over' } }
$running = (Get-Service SunshineService).Status -eq 'Running'
$step = Get-WatchStep $state ([pscustomobject]@{ Running = $running; Info = $info; Viewers = $viewers }) (Get-Date)
# Saved before the restart, so a restart that fails or hangs still counts.
Save $step.State $stateFile

$was = if (Test-Path $statusFile) { try { (Get-Content $statusFile -Raw | ConvertFrom-Json).vibeshine.action } catch {} }
if ($step.Action -eq 'restart' -or ($step.Action -ne 'none' -and $step.Action -ne $was)) { Write-Log "$($step.Action): $($step.Why)" }

$busy = @(
    if ($viewers -gt 0 -or $info.App) { 'stream' }
    if ($game) { 'game' }
    if ($ci) { 'ci' }
)
$problems = @(
    if (-not $running -or -not $info) { 'vibeshine-down' }
    if ($info -and -not $info.Hevc) { 'no-hevc' }
    if ($null -eq $viewers) { 'viewers-unknown' }
    if ($freeGb -lt $minFreeGb) { 'disk-low' }
)
Save ([ordered]@{
        checked_at   = (Get-Date).ToUniversalTime().ToString('o')
        busy         = $busy
        problems     = $problems
        disk_free_gb = $freeGb
        vibeshine    = [ordered]@{
            up = $null -ne $info; hevc = [bool]$info.Hevc; av1 = [bool]$info.Av1; viewers = $viewers
            action = $step.Action; why = $step.Why; restarts_last_hour = @($step.State.Restarts).Count
        }
    }) $statusFile

if ($step.Action -eq 'restart') {
    try { Restart-Service SunshineService -Force; Write-Log 'SunshineService restarted' } catch { Write-Log "restart failed: $_"; throw }
}
if ((Get-Item $log -ErrorAction SilentlyContinue).Length -gt 1MB) { Set-Content $log (Get-Content $log -Tail 2000) }
