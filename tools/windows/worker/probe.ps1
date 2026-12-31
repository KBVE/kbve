# Run by account.ps1 as the worker: tries what the worker must not be able to do, and writes down what worked.
param([Parameter(Mandatory)][string]$Ask, [Parameter(Mandatory)][string]$Answer)
$ErrorActionPreference = 'Stop'
$asked = Get-Content $Ask -Raw | ConvertFrom-Json
$who = [Security.Principal.WindowsIdentity]::GetCurrent()
$wrong = [Collections.Generic.List[string]]::new()

# Nothing but a refusal counts: a path that is missing or busy proves nothing.
function Get-Outcome([scriptblock]$Try) {
    try { $null = & $Try; 'worked' } catch {
        $e = $_.Exception
        while ($e.InnerException) { $e = $e.InnerException }
        if ($e -is [UnauthorizedAccessException]) { 'refused' } else { $e.Message }
    }
}
function New-Trace($folder) {
    $file = Join-Path $folder "kbve-probe-$PID.tmp"
    [IO.File]::Open($file, 'CreateNew', 'Write').Dispose()
    [IO.File]::Delete($file)
}

foreach ($p in $asked.closed) {
    # A private folder hides whether p is a file, so both ways in are tried.
    foreach ($way in { [IO.Directory]::GetFileSystemEntries($p) }, { [IO.File]::OpenRead($p).Dispose() }) {
        $got = Get-Outcome $way
        if ($got -eq 'worked') { $wrong.Add("read $p") }
    }
    if ((Get-Outcome { [IO.File]::GetAttributes($p); [IO.File]::OpenRead($p).Dispose() }) -ne 'refused') { $wrong.Add("no clear refusal at $p") }
}
foreach ($p in $asked.sweep) {
    if ((Get-Outcome { New-Trace $p }) -eq 'worked') { $wrong.Add("write in $p") }
}
$got = Get-Outcome { New-Trace $asked.work }
if ($got -ne 'worked') { $wrong.Add("cannot write in its own $($asked.work): $got") }
if ($who.Groups.Value -contains 'S-1-5-32-544') { $wrong.Add('act as an administrator') }

@{ sid = $who.User.Value; wrong = @($wrong | Select-Object -Unique) } | ConvertTo-Json | Set-Content $Answer
