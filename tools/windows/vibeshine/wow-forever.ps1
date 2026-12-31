# Vibeshine's WoW Forever app: presses Battle.net's Play, keeps WoW fullscreen and in front, relaunches it after a crash, and ends when WoW is quit.
# -Stop is the app's undo step: it closes WoW.
param([switch]$Stop)
$wow = 'C:\Program Files (x86)\World of Warcraft\_forever_\Wow.exe'
$bnet = 'C:\Program Files (x86)\Battle.net\Battle.net.exe'
$config = 'C:\Program Files (x86)\World of Warcraft\_forever_\WTF\Config.wtf'
# Battle.net needs time to start and log in before Play works, and Play time to hand off before Wow.exe appears.
$settle = 45
$grace = [TimeSpan]::FromSeconds(90)
# Play sits at the foot of Battle.net's left column; offsets measured on its 1.60 client from the window's bottom-left.
$play = @{ X = 167; FromBottom = 110 }
$log = Join-Path $PSScriptRoot 'wow-forever.log'

function Write-Log($m) { "$(Get-Date -Format s)  $m" | Add-Content $log }
function Get-Wow { Get-Process -Name Wow -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $wow } }

if ($Stop) {
    foreach ($w in Get-Wow) {
        $w.CloseMainWindow() | Out-Null
        if (-not $w.WaitForExit(15000)) { $w.Kill() }
    }
    Write-Log 'WoW closed'
    exit 0
}

Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Kbve -Name Win -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr e);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
'@
[Kbve.Win]::SetProcessDPIAware() | Out-Null

function Set-Foreground($h) {
    # Windows refuses SetForegroundWindow from a background process unless a key was just pressed; Alt is harmless.
    [Kbve.Win]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
    [Kbve.Win]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    [Kbve.Win]::SetForegroundWindow($h) | Out-Null
}

function Show-Wow {
    $w = Get-Wow | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
    if (-not $w) { return $false }
    $b = [Kbve.Win]::FindWindow('Chrome_WidgetWin_0', 'Battle.net')
    if ($b -ne [IntPtr]::Zero) { [Kbve.Win]::ShowWindow($b, 6) | Out-Null }
    [Kbve.Win]::ShowWindow($w.MainWindowHandle, 9) | Out-Null
    Set-Foreground $w.MainWindowHandle
    return $true
}

# Windowed fullscreen fills whatever display is streamed. The GPU renders and encodes the stream at once, so WoW is held to
# the stream's 60 fps without vsync's extra frame, and maxFPSBk keeps it from dropping to its background rate when unfocused.
$streamCvars = [ordered]@{ gxWindow = '1'; gxMaximize = '1'; vsync = '0'; maxFPS = '60'; maxFPSBk = '60' }

function Set-StreamConfig {
    # WoW rewrites Config.wtf on exit, so this holds only while it is down.
    $names = ($streamCvars.Keys | ForEach-Object { [regex]::Escape($_) }) -join '|'
    $lines = @(Get-Content $config | Where-Object { $_ -notmatch "^SET ($names) " })
    $lines + ($streamCvars.GetEnumerator() | ForEach-Object { "SET $($_.Key) `"$($_.Value)`"" }) | Set-Content $config
}

function Invoke-Play {
    # Battle.net's --exec only selects the game; launching it any way but Play leaves WoW at its login screen.
    Start-Process -FilePath $bnet -ArgumentList '--exec="launch wowf"'
    Start-Sleep -Seconds 5
    $h = [Kbve.Win]::FindWindow('Chrome_WidgetWin_0', 'Battle.net')
    if ($h -eq [IntPtr]::Zero) { Write-Log 'no Battle.net window'; return }
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $w = [Math]::Min(1440, $area.Width); $ht = [Math]::Min(1000, $area.Height)
    [Kbve.Win]::ShowWindow($h, 9) | Out-Null
    [Kbve.Win]::MoveWindow($h, $area.X, $area.Y, $w, $ht, $true) | Out-Null
    Set-Foreground $h
    Start-Sleep -Seconds 3
    [Kbve.Win]::SetCursorPos($area.X + $play.X, $area.Y + $ht - $play.FromBottom) | Out-Null
    [Kbve.Win]::mouse_event(0x2, 0, 0, 0, [UIntPtr]::Zero)
    [Kbve.Win]::mouse_event(0x4, 0, 0, 0, [UIntPtr]::Zero)
    Write-Log "pressed Play in a ${w}x$ht window"
}

Write-Log 'app started'
$launched = [DateTime]::MinValue
$shown = 0
$proc = $null
while ($true) {
    $alive = Get-Wow
    if ($proc -and $proc.HasExited -and -not $alive) {
        # Quitting the game ends the app, and with it the stream; a crash's nonzero code gets Play again.
        if ($proc.ExitCode -eq 0) { Write-Log 'WoW quit; app ends'; exit 0 }
        Write-Log "WoW exited with $($proc.ExitCode); relaunching"
        $proc = $null
        $launched = [DateTime]::MinValue
    }
    if ($alive) {
        if (-not $proc -or $proc.HasExited) {
            # The handle is opened now so the exit code survives the process.
            $proc = $alive[0]; $null = $proc.Handle
        }
        # WoW starts minimized when it is not handed the foreground, so a minimized WoW is restored whenever it is seen.
        $min = [Kbve.Win]::IsIconic($alive[0].MainWindowHandle)
        if (($alive[0].Id -ne $shown -or $min) -and (Show-Wow)) { $shown = $alive[0].Id; Write-Log "WoW $shown in front" }
    } elseif (([DateTime]::Now - $launched) -gt $grace) {
        if (-not (Get-Process -Name Battle.net -ErrorAction SilentlyContinue)) {
            Write-Log 'starting Battle.net'
            Start-Process -FilePath $bnet
            Start-Sleep -Seconds $settle
        }
        Set-StreamConfig
        Invoke-Play
        $launched = [DateTime]::Now
    }
    Start-Sleep -Seconds 5
}
