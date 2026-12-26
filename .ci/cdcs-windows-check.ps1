# Runs in the offline Windows clone (`vm-win run`, .ci/cdcs-windows-leg.sh): the released cdcs.exe without a model, from a
# folder whose name has a space and an umlaut. Exit code: the number of failed checks. ASCII only: Windows PowerShell
# reads a script without a byte order mark in the local code page.
$ErrorActionPreference = 'Continue'
$version = (Get-Content -Raw -LiteralPath W:\job\cdcs-version.txt).Trim()
$work = Join-Path 'C:\' ('cdcs test ' + [char]0x00FC + 'ber')
New-Item -ItemType Directory -Path $work -Force | Out-Null
$exe = Join-Path $work 'cdcs.exe'
# Run from the clone's own disk (memory-mapped reads from the share fail); a copy from the share can fail once: retry.
for ($try = 1; $try -le 5; $try++) {
    try { Copy-Item -LiteralPath W:\job\cdcs.exe -Destination $exe -Force -ErrorAction Stop; break }
    catch { Start-Sleep -Seconds 2 }
}
$script:failed = 0
function Check([string]$Name, [int]$WantCode, [string]$WantText, [string[]]$Arguments) {
    $said = ('' | & $exe @Arguments 2>&1 | ForEach-Object { "$_" } | Out-String).Trim()
    $ok = ($LASTEXITCODE -eq $WantCode) -and $said.Contains($WantText)
    if (-not $ok) { $script:failed++ }
    '{0} {1}: exit {2}: {3}' -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $Name, $LASTEXITCODE, $said
}
$models = Join-Path $work ('models ' + [char]0x00E4)
Check 'version' 0 "cdcs $version" @('--version')
Check 'help' 0 'usage: cdcs' @('--help')
Check 'list' 0 't-decision-1-0.8b-q8' @('--list')
Check 'unknown model' 2 'no model' @('--model', 'nope')
Check 'missing model' 2 'fetch it first' @('--model', 't-decision-1-0.8b-q8', '--models', $models)
"checks failed: $script:failed"
exit $script:failed
