# Hands GH_TOKEN and FORGEJO_USER/FORGEJO_TOKEN from the repo's .env to Git Credential Manager over stdin, minting the Forgejo token when missing; prints nothing secret.
param(
    # The Forgejo that holds the LFS blobs; the host of lfs.url in the repo's .lfsconfig when left out.
    [string]$LfsHost
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$env_ = Get-Content (Join-Path $repo '.env')

function Get-EnvValue($name) {
    $line = @($env_ | Where-Object { $_ -match "^\s*(?:export\s+)?$name\s*=" })[0]
    if ($line) { ($line -replace "^\s*(?:export\s+)?$name\s*=\s*", '').Trim().Trim('"').Trim("'") }
}

function Save-Credential($hostName, $user, $secret) {
    # The generic provider keeps a PAT; a host-specific one may erase it as an "expired OAuth token" (GCM's GitLab provider did).
    git config --global "credential.https://$hostName.provider" generic
    "protocol=https`nhost=$hostName`nusername=$user`npassword=$secret`n" | git credential-manager store
    "store $hostName exit: $LASTEXITCODE"
}

$tok = Get-EnvValue 'GH_TOKEN'
if (-not $tok) { throw 'GH_TOKEN not found in .env' }
Save-Credential 'github.com' 'x-access-token' $tok
git -C $repo fetch origin
"fetch exit: $LASTEXITCODE"

# The LFS blobs live on a Forgejo (.lfsconfig); every push checks its locks.
if (-not $LfsHost) {
    $url = git config -f (Join-Path $repo '.lfsconfig') --get lfs.url 2>$null
    $uri = $null
    if ($url -and [uri]::TryCreate($url, 'Absolute', [ref]$uri)) { $LfsHost = $uri.Host }
}
if (-not $LfsHost) {
    'skip  LFS: no lfs.url in .lfsconfig, pass -LfsHost'
    Remove-Variable tok
    return
}
$user = Get-EnvValue 'FORGEJO_USER'
if (-not $user) { $user = git config user.name }
$tok = Get-EnvValue 'FORGEJO_TOKEN'
if (-not $tok -and $user -and (Get-Command kubectl -ErrorAction SilentlyContinue)) {
    # Minted in Forgejo's own pod and written straight to .env.
    $name = "$($env:COMPUTERNAME.ToLower())-lfs-$(Get-Date -Format yyyyMMdd)"
    $tok = (kubectl -n forgejo exec deploy/forgejo -c forgejo -- forgejo admin user generate-access-token `
            --username $user --token-name $name --scopes write:repository --raw 2>$null | Select-Object -Last 1)
    if ($tok -and $tok.Trim() -match '^[0-9a-f]{40}$') {
        $tok = $tok.Trim()
        Add-Content (Join-Path $repo '.env') "FORGEJO_USER=$user", "FORGEJO_TOKEN=$tok"
        "minted Forgejo token $name for $user"
    } else {
        $tok = $null
        'skip  mint: kubectl could not reach Forgejo'
    }
}
if ($user -and $tok) {
    Save-Credential $LfsHost $user $tok
    git -C $repo lfs locks | Out-Null
    "lfs locks exit: $LASTEXITCODE"
} else {
    "skip  ${LfsHost}: set FORGEJO_USER and FORGEJO_TOKEN in .env, or run with kubectl access"
}
Remove-Variable tok, user
