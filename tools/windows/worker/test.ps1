# probe.ps1 against folders of its own, one of them closed to whoever runs this.
$ErrorActionPreference = 'Stop'
$script:failed = 0
function Check($name, $got, $want) {
    if ("$got" -ceq "$want") { "ok    $name" } else { "FAIL  ${name}: got '$got', want '$want'"; $script:failed++ }
}
$root = Join-Path ([IO.Path]::GetTempPath()) "kbve-probe-$PID"
$open, $shut, $work = 'open', 'shut', 'work' | ForEach-Object { (New-Item -ItemType Directory "$root\$_").FullName }
Set-Content "$open\file" 'x'
Set-Content "$shut\file" 'x'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$admin = [Security.Principal.WindowsIdentity]::GetCurrent().Groups.Value -contains 'S-1-5-32-544'
function Ask($closed, $sweep, $in = $work) {
    @{ closed = @($closed); sweep = @($sweep); work = $in } | ConvertTo-Json | Set-Content "$root\ask.json"
    & "$PSScriptRoot\probe.ps1" "$root\ask.json" "$root\answer.json"
    $a = Get-Content "$root\answer.json" -Raw | ConvertFrom-Json
    Check 'says who it is' $a.sid $sid
    # A runner service runs as SYSTEM, which is one.
    (@($a.wrong) | Where-Object { $_ -and -not ($admin -and $_ -eq 'act as an administrator') }) -join '; '
}
try {
    icacls $shut /deny "*${sid}:(OI)(CI)F" | Out-Null
    if ($LASTEXITCODE) { throw "icacls exit $LASTEXITCODE" }
    Check 'closed is fine' (Ask @($shut, "$shut\file") @($shut))[-1] ''
    Check 'an open folder is named' (Ask $open $shut)[-1] "read $open"
    Check 'an open file is named' (Ask "$open\file" $shut)[-1] "read $open\file; no clear refusal at $open\file"
    Check 'a writable folder is named' (Ask $shut $open)[-1] "write in $open"
    Check 'a missing path is no proof' (Ask "$root\none" $shut)[-1] "no clear refusal at $root\none"
    Check 'its own folder must work' ((Ask $shut $shut $shut)[-1] -like 'cannot write in its own*') 'True'
    Check 'nothing is left behind' (Get-ChildItem $open).Name 'file'
} finally {
    icacls $shut /remove:d "*$sid" | Out-Null
    Remove-Item $root -Recurse -Force
}
exit $script:failed
