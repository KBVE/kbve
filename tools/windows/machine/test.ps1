# decide.ps1's rules, with nothing of the machine touched.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'decide.ps1')
$script:failed = 0
function Check($name, $got, $want) {
    if ("$got" -ceq "$want") { "ok    $name" } else { "FAIL  ${name}: got '$got', want '$want'"; $script:failed++ }
}
$t0 = [datetime]'2026-12-24T17:00:00'
function Seen($hevc = $true, $viewers = 0, $app = $false, $running = $true, $answers = $true) {
    $info = if ($answers) { [pscustomobject]@{ Hevc = $hevc; Av1 = $hevc; App = $app } }
    [pscustomobject]@{ Running = $running; Info = $info; Viewers = $viewers }
}
# Feeds the same sight once a minute, through JSON as watch.ps1 does; returns the actions.
function Run($seen, $minutes, $state = (New-WatchState), $from = $t0) {
    $script:last = $state
    foreach ($i in 0..($minutes - 1)) {
        $step = Get-WatchStep $script:last $seen $from.AddMinutes($i)
        $script:last = $step.State | ConvertTo-Json -Depth 5 | ConvertFrom-Json
        $step.Action
    }
}

$xml = '<?xml version="1.0"?><root status_code="200"><ServerCodecModeSupport>{0}</ServerCodecModeSupport><currentgame>{1}</currentgame><state>{2}</state></root>'
$full = Read-ServerInfo ($xml -f 126026497, 0, 'SUNSHINE_SERVER_FREE')
Check 'all codecs' "$($full.Hevc) $($full.Av1) $($full.App)" 'True True False'
$bare = Read-ServerInfo ($xml -f 1, 0, 'SUNSHINE_SERVER_FREE')
Check 'h264 only' "$($bare.Hevc) $($bare.Av1)" 'False False'
Check 'an app left running' (Read-ServerInfo ($xml -f 1, 5, 'SUNSHINE_SERVER_BUSY')).App 'True'
Check 'not vibeshine' ($null -eq (Read-ServerInfo '<html><p></html>')) 'True'

Check 'healthy is left alone' ((Run (Seen) 10) -join ' ') (@('none') * 10 -join ' ')
Check 'lost HEVC restarts on the third check' ((Run (Seen $false) 3) -join ' ') 'none none restart'
Check 'never under a viewer' ((Run (Seen $false 1) 60) -contains 'restart') 'False'
Check 'never under an app' ((Run (Seen $false 0 $true) 60) -contains 'restart') 'False'
Check 'never when viewers are unknown' ((Run (Seen $false $null) 60) -contains 'restart') 'False'
Check 'lost HEVC gives up after three, for good' (@(Run (Seen $false) 300) -eq 'restart').Count 3
$null = Run (Seen) 1 $script:last $t0.AddHours(6)
Check 'and tries again once HEVC was back' ((Run (Seen $false) 3 $script:last $t0.AddHours(7)) -join ' ') 'none none restart'
Check 'silence restarts on the fifth check' ((Run (Seen -answers $false) 5) -join ' ') 'none none none none restart'
$null = Run (Seen) 1 ([pscustomobject]@{ Down = 4; NoHevc = 0; HevcTries = 0; Restarts = @() })
Check 'an answer starts the count over' $script:last.Down 0
Check 'a stopped service starts at once' (Run (Seen -running $false -answers $false) 1) 'restart'
Check 'at most three an hour' (@(Run (Seen -running $false -answers $false) 60) -eq 'restart').Count 3
Check 'and more the next hour' (@(Run (Seen -running $false -answers $false) 120) -eq 'restart').Count 6
exit $script:failed
