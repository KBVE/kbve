# Run as admin, and again after a Vibeshine update recreates its rules.
# TCP (web UI, pairing, signaling) answers only the LAN and WireGuard networks in -Allowed; UDP stays open so WebRTC can connect browser-to-PC.
param([string[]]$Allowed)
$ErrorActionPreference = 'Stop'
# No default: the networks are yours, and a wrong one would lock the web UI out. VIBESHINE_ALLOWED stands in
# when -Allowed is not passed, and either may hold several networks, comma separated.
if (-not $Allowed) { $Allowed = @($env:VIBESHINE_ALLOWED) }
$Allowed = @($Allowed -split '\s*,\s*' | Where-Object { $_ })
if (-not $Allowed) { throw 'name the networks TCP may come from: -Allowed <network>[,<network>...] or VIBESHINE_ALLOWED' }
$exe = 'C:\Program Files\Sunshine\sunshine.exe'

foreach ($r in Get-NetFirewallRule | Where-Object { $_.DisplayName -in 'Vibeshine', 'Vibeshine Service' }) {
    $r | Set-NetFirewallRule -Protocol TCP -RemoteAddress $Allowed
    "OK    $($r.DisplayName): TCP from $($Allowed -join ', ')"
}
Get-NetFirewallRule -Name 'Vibeshine-UDP-In' -ErrorAction SilentlyContinue | Remove-NetFirewallRule
New-NetFirewallRule -Name 'Vibeshine-UDP-In' -DisplayName 'Vibeshine UDP (WebRTC + stream media, any network)' `
    -Direction Inbound -Program $exe -Protocol UDP -RemoteAddress Any -Profile Any -Action Allow | Out-Null
'OK    Vibeshine-UDP-In: sunshine.exe UDP from anywhere'
