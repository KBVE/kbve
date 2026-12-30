# What the watchdog does about what it saw. No side effects, so test.ps1 can run it anywhere.

# GameStream's ServerCodecModeSupport bits.
$HevcBit = 0x100
$Av1Bit = 0x10000

function Read-ServerInfo([string]$Xml) {
    try { $root = ([xml]$Xml).root } catch { return $null }
    if (-not $root -or -not $root.state) { return $null }
    $codecs = [long]$root.ServerCodecModeSupport
    [pscustomobject]@{
        Hevc = ($codecs -band $HevcBit) -ne 0
        Av1  = ($codecs -band $Av1Bit) -ne 0
        # Set for Moonlight and for an app left running; a browser stream does not show here.
        App  = "$($root.state)" -ne 'SUNSHINE_SERVER_FREE' -or "$($root.currentgame)" -notin '', '0'
    }
}

function New-WatchState { [pscustomobject]@{ Down = 0; NoHevc = 0; HevcTries = 0; Restarts = @() } }

# $Seen: Running, Info (Read-ServerInfo or null), Viewers (null = unknown). Returns the next state, the action and why.
function Get-WatchStep($State, $Seen, [datetime]$Now) {
    $down = if ($Seen.Info) { 0 } else { $State.Down + 1 }
    $noHevc = if (-not $Seen.Info) { $State.NoHevc } elseif ($Seen.Info.Hevc) { 0 } else { $State.NoHevc + 1 }
    $tries = if ($Seen.Info -and $Seen.Info.Hevc) { 0 } else { $State.HevcTries }
    $recent = @($State.Restarts | Where-Object { $_ -and ([datetime]$_) -gt $Now.AddHours(-1) })
    $action = 'none'; $why = ''

    if (-not $Seen.Running) { $action = 'restart'; $why = 'the service is stopped' }
    # Five, not three: the host answers slowly under a build while its stream still runs.
    elseif ($down -ge 5) { $action = 'restart'; $why = "no answer $down times" }
    elseif ($noHevc -ge 3) {
        if ($tries -ge 3) { $action = 'gave-up'; $why = 'three restarts did not bring HEVC back' }
        elseif ($null -eq $Seen.Viewers) { $action = 'wait'; $why = 'HEVC is gone, and who is watching is unknown' }
        elseif ($Seen.Viewers -gt 0 -or $Seen.Info.App) { $action = 'wait'; $why = 'HEVC is gone, but the host is in use' }
        else { $action = 'restart'; $why = 'HEVC is gone'; }
    }
    if ($action -eq 'restart' -and $recent.Count -ge 3) { $action = 'gave-up'; $why = "$why; three restarts in the last hour" }
    if ($action -eq 'restart') {
        if ($why -eq 'HEVC is gone') { $tries++ }
        $recent += $Now
        $down = 0; $noHevc = 0
    }
    [pscustomobject]@{
        Action = $action
        Why    = $why
        State  = [pscustomobject]@{ Down = $down; NoHevc = $noHevc; HevcTries = $tries; Restarts = @($recent) }
    }
}
