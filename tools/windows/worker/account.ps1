# Run as admin, and again to repair or recheck. Makes the kbve-worker account agent jobs run under, closes this machine's
# private folders to it, then signs in as it to prove that. -Remove takes the account away and keeps its work folder.
# -RunnerDir is the CI runner's folder, and -Close names more folders every account may write in by default; give -Remove the same ones.
param([switch]$Remove, [string]$RunnerDir = 'C:\actions-runner', [string[]]$Close = @())
$ErrorActionPreference = 'Stop'
$name = 'kbve-worker'
$mark = 'kbve agent worker (tools/windows/worker)'
$work = 'C:\kbve-worker'
$pwsh = 'C:\Program Files\PowerShell\7\pwsh.exe'
$hidden = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\SpecialAccounts\UserList'
# CI runs what is in the runner's folder as SYSTEM, so write access there is the whole machine; any account has it by default.
$shut = @($RunnerDir; 'C:\Tools'; 'C:\Program Files\Sunshine\config'; $Close) | Where-Object { $_ -and (Test-Path $_) }

$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'run this in PowerShell as administrator' }

function Set-Access {
    icacls @args | Out-Null
    if ($LASTEXITCODE) { throw "icacls $args exit $LASTEXITCODE" }
}

$account = Get-LocalUser $name -ErrorAction SilentlyContinue
if ($account -and $account.Description -ne $mark) { throw "an account named $name exists that this script did not make; left alone" }

if ($Remove) {
    if (-not $account) { "OK    no $name account"; exit 0 }
    $running = Get-Process -IncludeUserName | Where-Object UserName -Like "*\$name"
    if ($running) { throw "$name still runs: $(($running.Name | Sort-Object -Unique) -join ', ')" }
    Disable-LocalUser $name
    foreach ($d in $shut) { Set-Access $d /remove:d "*$($account.SID)" }
    Get-CimInstance Win32_UserProfile -Filter "SID='$($account.SID)'" | Remove-CimInstance
    if (Test-Path $hidden) { Remove-ItemProperty $hidden $name -ErrorAction SilentlyContinue }
    Remove-LocalUser $name
    "OK    $name and its profile are gone, its Claude sign-in with them"
    if (Test-Path $work) { "      $work is kept: it may hold work nobody pushed" }
    exit 0
}

if ($account) {
    $password = Read-Host -AsSecureString "Password of $name (hidden)"
} else {
    if (Test-Path $work) { "note: $work exists already and will be handed to $name" }
    $password = Read-Host -AsSecureString "New password for $name (hidden)"
    $again = Read-Host -AsSecureString 'The same again'
    $same = [Net.NetworkCredential]::new('', $password).Password -ceq [Net.NetworkCredential]::new('', $again).Password
    if (-not $same -or -not $password.Length) { throw 'empty, or the two differ; nothing was made' }
    # Off until every folder is closed to it.
    $account = New-LocalUser $name -Password $password -Description $mark -PasswordNeverExpires -Disabled
    "OK    $name made, still off"
}

try {
    $users = [Security.Principal.SecurityIdentifier]'S-1-5-32-545'
    if ($account.SID -notin (Get-LocalGroupMember -SID $users).SID) { Add-LocalGroupMember -SID $users -Member $account }

    foreach ($d in $shut) {
        "      closing $d (a large folder takes a while)"
        Set-Access $d /deny "*$($account.SID):(OI)(CI)F"
    }
    New-Item -ItemType Directory -Force $work | Out-Null
    Set-Access $work /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' "*$($account.SID):(OI)(CI)M"
    "OK    $work is its folder"

    # Off the sign-in screen, so a stream of that screen looks the same.
    if (-not (Test-Path $hidden)) { New-Item $hidden -Force | Out-Null }
    Set-ItemProperty $hidden $name 0 -Type DWord
    Enable-LocalUser $name

    $homes = (Get-CimInstance Win32_UserProfile -Filter 'Special=FALSE' | Where-Object SID -NE $account.SID).LocalPath
    $secrets = Join-Path (Resolve-Path "$PSScriptRoot\..\..\..") '.env'
    $closed = @($homes; $shut; $secrets) | Where-Object { $_ -and (Test-Path $_) }
    # ProgramData and the recycle bin take files from everyone by design.
    $sweep = @(
        (Get-ChildItem C:\ -Directory -Force | Where-Object { $_.Name -notin 'ProgramData', '$Recycle.Bin' -and $_.FullName -ne $work }).FullName
        [Environment]::GetEnvironmentVariable('Path', 'Machine') -split ';' | ForEach-Object { [Environment]::ExpandEnvironmentVariables($_) }
    ) | Where-Object { $_ -and (Test-Path $_) } | Sort-Object -Unique

    $ask = Join-Path $work 'probe.json'
    $answer = Join-Path $work 'probe-answer.json'
    Remove-Item $answer -ErrorAction SilentlyContinue
    @{ closed = @($closed); sweep = @($sweep); work = $work } | ConvertTo-Json | Set-Content $ask
    Copy-Item "$PSScriptRoot\probe.ps1" $work -Force
    $as = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
    $flags = '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', "$work\probe.ps1", $ask, $answer
    Start-Process $pwsh -ArgumentList $flags -Credential $as -LoadUserProfile -UseNewEnvironment -WorkingDirectory $work -WindowStyle Hidden -Wait
    if (-not (Test-Path $answer)) { throw "the check did not run as $name" }
    $result = Get-Content $answer -Raw | ConvertFrom-Json
    Remove-Item $ask, $answer, "$work\probe.ps1"
    if ($result.sid -ne $account.SID.Value) { throw "the check ran as $($result.sid), not as $name" }
    if ($result.wrong) { throw "$name can do what it must not:`n  $($result.wrong -join "`n  ")" }
    "OK    checked as ${name}: $($closed.Count) private places closed, $($sweep.Count) shared ones not writable, not an administrator"
} catch {
    Disable-LocalUser $name -ErrorAction SilentlyContinue
    "FAIL  $name is switched off; run this again once fixed, or -Remove"
    throw
}
