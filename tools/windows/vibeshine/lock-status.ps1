# Read-only: what could lock, sleep or sign out this PC after a viewer leaves, and what did. Run as admin, signed in as the streaming user.
param([ValidateRange(1, 90)][int]$Days = 3)

function Section($t) { "`n== $t ==" }
function Reg($path, $name) {
    $v = (Get-ItemProperty -Path $path -Name $name -ErrorAction SilentlyContinue).$name
    if ($null -eq $v) { '(not set)' } else { $v }
}
function Row($label, $value, $note) { '{0,-34} {1,-16} {2}' -f $label, $value, $note }

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { 'NOTE  not elevated: power requests and lock events are left out.' }

Section 'Power plan (plugged in; seconds, 0 = never)'
# Raw GUIDs, because powercfg hides some of these and localizes every label.
$sleep = '238c9fa8-0aad-41ed-83f4-97be242c8f20'
$video = '7516b95f-f776-4464-8c53-06167f40cc99'
$none = 'fea3413e-7e05-4911-9a71-700331f1c294'
$plan = @(
    @('Display off', $video, '3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e', ''),
    @('Display off while locked', $video, '8ec4b3a5-6868-48c2-be75-4f3044be88a7', ''),
    @('Sleep', $sleep, '29f6c1db-86da-48c5-9fdb-f2b67b1f44da', 'a sleeping host drops its viewers'),
    @('Sleep after unattended wake', $sleep, '7bc4a2f9-d8fc-4469-b07b-33eb785aaca0', ''),
    @('Hibernate', $sleep, '9d7815a6-7ee4-497e-8888-515a05f02364', ''),
    @('Password on wake (1 = yes)', $none, '0e796bdb-100d-47d6-a2d5-f7d2daa51f51', '')
)
foreach ($p in $plan) {
    $hex = @((powercfg /qh SCHEME_CURRENT $p[1] $p[2] 2>$null) -match '0x[0-9a-fA-F]+\s*$')
    $v = '(unknown)'
    # The last two values are the AC and DC settings; the ones above them are the allowed range.
    if ($hex.Count -ge 2 -and $hex[-2] -match '0x([0-9a-fA-F]+)\s*$') { $v = [Convert]::ToInt64($Matches[1], 16) }
    Row $p[0] $v $p[3]
}
powercfg /a
if ($admin) { 'Held awake by:'; powercfg /requests }

Section 'Lock and sign-in'
$desktop = 'HKCU:\Control Panel\Desktop'
$policy = 'HKCU:\Software\Policies\Microsoft\Windows\Control Panel\Desktop'
Row 'Inactivity lock (s)' (Reg 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' 'InactivityTimeoutSecs') 'locks after this long without input'
Row 'Screen saver on' (Reg $desktop 'ScreenSaveActive') ''
Row 'Screen saver program' (Reg $desktop 'SCRNSAVE.EXE') '(not set) = none will run'
Row 'Screen saver locks' (Reg $desktop 'ScreenSaverIsSecure') ''
Row 'Screen saver after (s)' (Reg $desktop 'ScreenSaveTimeOut') ''
Row 'Screen saver locks, by policy' (Reg $policy 'ScreenSaverIsSecure') ''
Row 'Screen saver after (s), by policy' (Reg $policy 'ScreenSaveTimeOut') ''
Row 'Sign-in delay after display off' (Reg $desktop 'DelayLockInterval') 'seconds; 4294967295 or -1 = never'
Row 'Dynamic lock' (Reg 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' 'EnableGoodbye') '1 = locks when the paired phone leaves'
Row 'Automatic sign-in' (Reg 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon' 'AutoAdminLogon') ''

Section 'Displays Windows sees now'
Get-PnpDevice -Class Display, Monitor -PresentOnly -ErrorAction SilentlyContinue |
    Format-Table -AutoSize Class, Status, FriendlyName | Out-String | ForEach-Object Trim

$sunshine = 'C:\Program Files\Sunshine'
Section 'Vibeshine display settings (absent = default)'
Get-Content "$sunshine\config\sunshine.conf" -ErrorAction SilentlyContinue |
    Where-Object { $_ -match '^\s*(output_name|virtual_display_mode|virtual_display_layout|dd_configuration_option|dd_activate_virtual_display|dd_config_revert_on_disconnect|dd_config_revert_delay|dd_paused_virtual_display_timeout_secs|dd_remove_virtual_display_after_restore)\s*=' }

Section "Events, last $Days day(s)"
$since = (Get-Date).AddDays(-$Days)
$watch = @(
    @{ Log = 'System'; Provider = 'Microsoft-Windows-Kernel-Power'; Ids = @{ 41 = 'lost power or crashed'; 42 = 'SLEEP'; 506 = 'MODERN STANDBY in'; 507 = 'modern standby out' } },
    @{ Log = 'System'; Provider = 'Microsoft-Windows-Power-Troubleshooter'; Ids = @{ 1 = 'woke from sleep' } },
    @{ Log = 'System'; Provider = 'Microsoft-Windows-Winlogon'; Ids = @{ 7001 = 'signed in'; 7002 = 'SIGNED OUT' } },
    @{ Log = 'System'; Provider = 'User32'; Ids = @{ 1074 = 'restart or shutdown requested' } },
    @{ Log = 'System'; Provider = 'Display'; Ids = @{ 4101 = 'graphics driver reset' } },
    @{ Log = 'Microsoft-Windows-TerminalServices-LocalSessionManager/Operational'; Ids = @{ 23 = 'SESSION SIGNED OUT'; 24 = 'session disconnected'; 25 = 'session reconnected' } }
)
if ($admin) { $watch += @{ Log = 'Security'; Provider = 'Microsoft-Windows-Security-Auditing'; Ids = @{ 4800 = 'LOCKED'; 4801 = 'unlocked' } } }
$events = foreach ($w in $watch) {
    $filter = @{ LogName = $w.Log; Id = [int[]]$w.Ids.Keys; StartTime = $since }
    if ($w.Provider) { $filter.ProviderName = $w.Provider }
    try {
        Get-WinEvent -FilterHashtable $filter -ErrorAction Stop |
            ForEach-Object { [pscustomobject]@{ Time = $_.TimeCreated; What = $w.Ids[[int]$_.Id] } }
    } catch {
        if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') { Write-Warning "$($w.Log) $($w.Provider): $($_.Exception.Message)" }
    }
}
# Windows records a lock only when this audit is on, so silence proves nothing.
if ($admin) {
    'Lock auditing (Other Logon/Logoff Events):'
    auditpol /get /subcategory:'{0CCE921C-69AE-11D9-BED3-505054503030}' | Select-Object -Last 2
}

$logs = Get-ChildItem "$sunshine\logs", "$sunshine\config\logs" -Filter '*.log*' -ErrorAction SilentlyContinue |
    Where-Object LastWriteTime -GE $since
$seen = foreach ($m in $logs | Select-String -Pattern 'CLIENT (DIS)?CONNECTED|[Ll]ock screen|secure desktop|Display cleanup:|Display restore:|Virtual display recovery:') {
    if ($m.Line -match '^\[(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)') {
        $t = [datetime]$Matches[1]
        if ($t -ge $since) { [pscustomobject]@{ Time = $t; What = "vibeshine: $($m.Line -replace '^.*?\]:?\s*')" } }
    } else {
        Write-Warning "unread log line in $($m.Filename):$($m.LineNumber)"
    }
}
$all = @($events) + @($seen) | Where-Object { $_ } | Sort-Object Time
if ($all) { $all | ForEach-Object { '{0:yyyy-MM-dd HH:mm:ss}  {1}' -f $_.Time, $_.What } } else { 'none found' }
