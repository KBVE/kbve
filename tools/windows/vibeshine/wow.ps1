# Run as admin. Adds WoW Forever to Vibeshine's apps beside the others, and removes the old always-on logon task.
# The previous apps.json is kept beside it as apps.json.<timestamp>.bak.
$ErrorActionPreference = 'Stop'
$dir = 'C:\ProgramData\kbve\vibeshine'
$keeper = Join-Path $dir 'wow-forever.ps1'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'wow-forever.ps1') $keeper -Force
"OK    app script at $keeper"

if (Get-ScheduledTask -TaskName 'kbve-wow-forever' -ErrorAction SilentlyContinue) {
    Stop-ScheduledTask -TaskName 'kbve-wow-forever'
    Unregister-ScheduledTask -TaskName 'kbve-wow-forever' -Confirm:$false
    'OK    logon task kbve-wow-forever removed'
}

$pwsh = "`"C:\Program Files\PowerShell\7\pwsh.exe`" -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$keeper`""
$apps = 'C:\Program Files\Sunshine\config\apps.json'
Copy-Item $apps "$apps.$(Get-Date -Format yyyyMMdd-HHmmss).bak"
$json = Get-Content $apps -Raw | ConvertFrom-Json
$json.apps = @($json.apps | Where-Object { $_.name -ne 'WoW Forever' }) + [pscustomobject][ordered]@{
    name           = 'WoW Forever'
    uuid           = '3f0c6a52-8a4e-4c55-9d7b-77f0e0a1b2c3'
    'image-path'   = 'desktop.png'
    cmd            = $pwsh
    'auto-detach'  = $false
    'wait-all'     = $false
    # The host answers nothing while it waits; the script has nothing to save.
    'exit-timeout' = 1
    'prep-cmd'     = @([ordered]@{ do = ''; undo = "$pwsh -Stop" })
}
$json | ConvertTo-Json -Depth 6 | Set-Content $apps -Encoding utf8NoBOM
"OK    $apps lists: $(($json.apps.name) -join ', ')"

Restart-Service SunshineService
'OK    SunshineService restarted'
