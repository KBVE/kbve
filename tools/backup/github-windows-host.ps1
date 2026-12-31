$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

try {
    $configPath = Join-Path $env:USERPROFILE '.config\kbve\backup-windows.json'
    $config = Get-Content -Raw -LiteralPath $configPath | ConvertFrom-Json
    foreach ($key in @('data_dir', 'wg_dir', 'log_dir')) {
        $value = $config.$key
        if (-not $value -or -not [IO.Path]::IsPathFullyQualified($value) -or -not (Test-Path -LiteralPath $value -PathType Container)) {
            throw 'Invalid private host configuration.'
        }
        $path = [IO.Path]::GetFullPath($value).TrimEnd('\') + '\'
        $checkout = [IO.Path]::GetFullPath((Get-Location).Path).TrimEnd('\') + '\'
        if ($path.StartsWith($checkout, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Private host configuration must be outside the checkout.'
        }
    }
    if (-not $config.member -or $config.member -notmatch '^[a-z0-9][a-z0-9-]*$') {
        throw 'Invalid member.'
    }
    $env:BACKUP_DATA_DIR = $config.data_dir
    $env:KBVE_WG_DIR = $config.wg_dir
    $env:KBVE_MEMBER = $config.member
    $log = Join-Path $config.log_dir 'backup-windows-github.log'
    foreach ($operation in @('whoami', 'drives')) {
        & cargo run --locked -q -p backup -- $operation *>> $log
        if ($LASTEXITCODE -ne 0) { throw 'Private host probe failed.' }
    }
    Write-Output 'Private host probe finished; details remain on the host.'
} catch {
    Write-Error 'Private host probe failed; inspect the host configuration and private log.'
    exit 1
}
