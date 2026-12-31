# Parses every script here without running it.
$bad = 0; $tok = $errs = $null
foreach ($f in Get-ChildItem $PSScriptRoot -Filter *.ps1 -Recurse) {
    $null = [System.Management.Automation.Language.Parser]::ParseFile($f.FullName, [ref]$tok, [ref]$errs)
    foreach ($e in $errs) { Write-Error "$($f.FullName):$($e.Extent.StartLineNumber): $($e.Message)"; $bad++ }
}
exit $bad
