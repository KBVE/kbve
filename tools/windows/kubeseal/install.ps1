# Installs kubeseal into C:\Tools\kubeseal from Bitnami's GitHub release, checked against the release's checksums.
param([string]$Version = '0.41.2')
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:USERPROFILE "Downloads\kubeseal-$Version"
$dest = 'C:\Tools\kubeseal'
$base = "https://github.com/bitnami/sealed-secrets/releases/download/v$Version"
$tgz = "kubeseal-$Version-windows-amd64.tar.gz"

New-Item -ItemType Directory -Force $dir, $dest | Out-Null
Invoke-WebRequest "$base/$tgz" -OutFile "$dir\$tgz"
Invoke-WebRequest "$base/sealed-secrets_${Version}_checksums.txt" -OutFile "$dir\checksums.txt"
$want = ((Get-Content "$dir\checksums.txt" | Where-Object { $_ -match "$([regex]::Escape($tgz))$" }) -split '\s+')[0]
$got = (Get-FileHash "$dir\$tgz" -Algorithm SHA256).Hash.ToLower()
if (-not $want -or $want -ne $got) { throw "checksum mismatch: want $want, got $got" }
tar -xzf "$dir\$tgz" -C $dest kubeseal.exe
$p = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($p -notlike "*$dest*") { [Environment]::SetEnvironmentVariable('Path', "$p;$dest", 'User') }
& "$dest\kubeseal.exe" --version
