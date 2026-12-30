# Mints kbve.com's two scoped Vibeshine tokens and seals them into vibeshine-sealedsecret.yaml; no token is shown or written in plain text.
# -Cert is the sealed-secrets controller's public certificate and -File the manifest to reseal; each falls back to
# VIBESHINE_SEALED_CERT / VIBESHINE_SEALED_FILE, then to a path under kube/ in this repo.
param([string]$Log, [string]$Cert = $env:VIBESHINE_SEALED_CERT, [string]$File = $env:VIBESHINE_SEALED_FILE)
$ErrorActionPreference = 'Stop'
$base = 'https://localhost:47990'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
if (-not $Cert) { $Cert = Join-Path $repo 'kube\sealed-secrets\pub-cert.pem' }
if (-not $File) { $File = Join-Path $repo 'kube\kbve\manifests\vibeshine-sealedsecret.yaml' }
$kubeseal = (Get-Command kubeseal -ErrorAction SilentlyContinue).Source ?? 'C:\Tools\kubeseal\kubeseal.exe'
$out = New-Object System.Collections.Generic.List[string]
function W($s) { $out.Add("$s"); Write-Host $s }

$sess = $null; $csrf = $null
function Invoke-Vs($method, $path, $body, [hashtable]$extra = @{}) {
    $h = @{ Accept = 'application/json'; Origin = $base; Referer = "$base/" } + $extra
    if ($method -ne 'GET' -and -not $extra.ContainsKey('Authorization')) { $h['X-CSRF-Token'] = $script:csrf }
    $p = @{ Uri = "$base$path"; Method = $method; Headers = $h; SkipCertificateCheck = $true; SkipHttpErrorCheck = $true }
    if (-not $extra.ContainsKey('Authorization')) { $p.WebSession = $script:sess }
    if ($null -ne $body) { $p.Body = ($body | ConvertTo-Json -Depth 6 -Compress); $p.ContentType = 'application/json' }
    $r = Invoke-WebRequest @p
    [pscustomobject]@{ Status = [int]$r.StatusCode; Json = $(try { $r.Content | ConvertFrom-Json } catch { $null }) }
}
function Get-Csrf {
    (Invoke-RestMethod "$base/api/csrf-token" -SkipCertificateCheck -WebSession $script:sess -Headers @{ Accept = 'application/json' }).csrf_token
}

# Exactly what apps/kbve/web/src/components/dashboard/vibeshineService.ts calls through the proxy.
$dashWanted = [ordered]@{
    '^/api/apps$' = @('GET'); '^/api/session/status$' = @('GET'); '^/api/apps/close$' = @('POST')
    '^/api/host/info$' = @('GET'); '^/api/host/stats$' = @('GET')
    '^/api/restart$' = @('POST'); '^/api/display/terminate_virtual$' = @('POST')
}

try {
    if (-not (Test-Path $kubeseal)) { throw "kubeseal not found; run tools\windows\kubeseal\install.ps1" }
    # Checked before the login, so no token is minted that could not be sealed.
    foreach ($p in $cert, $file) {
        if (-not (Test-Path $p)) { throw "not found: $p; pass -Cert and -File, or set VIBESHINE_SEALED_CERT and VIBESHINE_SEALED_FILE" }
    }
    Write-Host "Vibeshine: mint and seal the kbve.com tokens`n" -ForegroundColor Cyan
    $script:sess = New-Object Microsoft.PowerShell.Commands.WebRequestSession
    Invoke-WebRequest "$base/api/auth/status" -SkipCertificateCheck -WebSession $script:sess -Headers @{ Accept = 'application/json' } | Out-Null
    $script:csrf = Get-Csrf
    if (-not $script:csrf) { throw 'no CSRF token from Vibeshine' }

    for ($try = 1; $try -le 3; $try++) {
        $user = Read-Host 'Vibeshine admin username'
        $pw = [Net.NetworkCredential]::new('', (Read-Host -AsSecureString 'Vibeshine admin password (hidden)')).Password
        $r = Invoke-Vs POST '/api/auth/login' @{ username = $user; password = $pw; remember_me = $false }
        Remove-Variable pw
        if ($r.Status -lt 300) { break }
        Write-Host "  Login refused (HTTP $($r.Status)). Try again." -ForegroundColor Yellow
        if ($try -eq 3) { throw "login failed 3 times (HTTP $($r.Status))" }
    }
    W 'OK    logged in to Vibeshine'
    $script:csrf = Get-Csrf

    $routes = (Invoke-Vs GET '/api/token/routes' $null).Json
    $routes = if ($routes -is [array]) { $routes } else { $routes.routes }
    $norm = $routes | ForEach-Object { [pscustomobject]@{ path = [string]$_.path; methods = @($_.methods ?? $_.verbs | ForEach-Object { "$_".ToUpper() }) } }
    W "routes offered: $($norm.Count)"

    $webScopes = @($norm | Where-Object { $_.path -like '/api/webrtc/*' } | ForEach-Object { @{ path = $_.path; methods = $_.methods } })
    $missing = @($dashWanted.Keys | Where-Object { $k = $_; -not ($norm | Where-Object { $_.path -match $k }) })
    if ($missing) { throw "Vibeshine offers no route matching $($missing -join ', ')" }
    $dashScopes = foreach ($k in $dashWanted.Keys) {
        $m = $norm | Where-Object { $_.path -match $k } | Select-Object -First 1
        $meth = @($dashWanted[$k] | Where-Object { $m.methods -contains $_ })
        if (-not $meth) { throw "route $($m.path) does not offer $($dashWanted[$k] -join ',')" }
        @{ path = $m.path; methods = $meth }
    }
    if (-not $webScopes) { throw 'Vibeshine offers no /api/webrtc/ routes' }
    W '--- webrtc-token scopes ---'; $webScopes | ForEach-Object { W "  $($_.methods -join ',')  $($_.path)" }
    W '--- api-token scopes ---'; $dashScopes | ForEach-Object { W "  $($_.methods -join ',')  $($_.path)" }

    $mint = {
        param($scopes)
        $r = Invoke-Vs POST '/api/token' @{ scopes = @($scopes) }
        if ($r.Status -ge 300 -or -not $r.Json.token) { throw "token create failed (HTTP $($r.Status))" }
        [string]$r.Json.token
    }
    $web = & $mint $webScopes
    $api = & $mint $dashScopes
    W "OK    minted both tokens (lengths $($web.Length), $($api.Length))"

    $t1 = Invoke-Vs GET '/api/webrtc/sessions' $null @{ Authorization = "Bearer $web" }
    $t2 = Invoke-Vs GET '/api/apps' $null @{ Authorization = "Bearer $api" }
    $t3 = Invoke-Vs GET '/api/config' $null @{ Authorization = "Bearer $api" }
    W "check webrtc-token GET /api/webrtc/sessions: HTTP $($t1.Status) (want 200)"
    W "check api-token    GET /api/apps:            HTTP $($t2.Status) (want 200)"
    W "check api-token    GET /api/config:          HTTP $($t3.Status) (want 401/403)"
    if ($t1.Status -ne 200 -or $t2.Status -ne 200 -or $t3.Status -lt 400) { throw 'a token check failed; nothing sealed' }

    $b64 = { param($s) [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($s)) }
    $secret = [ordered]@{
        apiVersion = 'v1'; kind = 'Secret'
        metadata   = [ordered]@{ name = 'vibeshine-config'; namespace = 'kbve' }
        data       = [ordered]@{ 'api-token' = (& $b64 $api); 'webrtc-token' = (& $b64 $web) }
    } | ConvertTo-Json -Depth 5 -Compress
    Remove-Variable web, api
    $sealed = $secret | & $kubeseal --cert $cert --format json
    Remove-Variable secret
    if ($LASTEXITCODE -ne 0) { throw "kubeseal exit $LASTEXITCODE" }
    $enc = ($sealed -join "`n" | ConvertFrom-Json).spec.encryptedData

    $hit = 0
    $lines = foreach ($l in (Get-Content $file)) {
        if ($l -match '^(\s+)api-token:\s') { $hit++; "$($Matches[1])api-token: $($enc.'api-token')" }
        elseif ($l -match '^(\s+)webrtc-token:\s') { $hit++; "$($Matches[1])webrtc-token: $($enc.'webrtc-token')" }
        else { $l }
    }
    if ($hit -ne 2) { throw "expected 2 encryptedData lines, matched $hit" }
    [IO.File]::WriteAllText($file, (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
    W 'OK    sealed both keys into vibeshine-sealedsecret.yaml; revoke the previous pair on the API Tokens page'
} catch {
    W "FAIL  $($_.Exception.Message)"
} finally {
    if ($script:sess) { try { Invoke-Vs POST '/api/auth/logout' $null | Out-Null } catch {} }
}
if ($Log) { $out | Set-Content -Path $Log -Encoding UTF8 }
