# Run as admin. Forgets the Vibeshine admin login so the web UI offers to create one; pairings and settings stay.
$ErrorActionPreference = 'Stop'
$f = 'C:\Program Files\Sunshine\config\sunshine_state.json'
try {
    Stop-Service SunshineService
    $bak = "$f.$(Get-Date -Format yyyyMMdd-HHmmss).bak"
    Copy-Item $f $bak
    "OK    backup: $bak"
    $j = Get-Content $f -Raw | ConvertFrom-Json
    foreach ($k in 'username', 'salt', 'password') { $j.PSObject.Properties.Remove($k) }
    [IO.File]::WriteAllText($f, ($j | ConvertTo-Json -Depth 20), [Text.UTF8Encoding]::new($false))
    "OK    login cleared; open https://localhost:47990 to set a new one"
} finally {
    Start-Service SunshineService
}
