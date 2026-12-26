# Runs in the offline Windows clone (`vm-win run`, .ci/cdcs-windows-leg.sh): the released cdcs.exe without a model, from a
# folder whose name has a space and an umlaut. Exit code: the number of failed checks. ASCII only: Windows PowerShell
# reads a script without a byte order mark in the local code page.
# The parameters are for trying the script elsewhere; `vm-win run` passes none.
param([string]$Job = 'W:\job', [string]$Root = 'C:\')
$ErrorActionPreference = 'Continue'
# Any error that would end the script fails it.
trap { "FAIL the check itself: $_"; exit 1 }
$versionFile = Join-Path $Job 'cdcs-version.txt'
if (-not (Test-Path -LiteralPath $versionFile -PathType Leaf)) { "FAIL there is no $versionFile"; exit 1 }
$version = "$(Get-Content -Raw -LiteralPath $versionFile)".Trim()
if (-not $version) { "FAIL $versionFile is empty"; exit 1 }
$work = Join-Path $Root ('cdcs test ' + [char]0x00FC + 'ber')
New-Item -ItemType Directory -Path $work -Force | Out-Null
$exe = Join-Path $work 'cdcs.exe'
# Run from the clone's own disk (memory-mapped reads from the share fail); a copy from the share can fail once: retry.
# Never go on with a file of an earlier run.
if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe -Force -ErrorAction Stop }
$copied = $false
for ($try = 1; $try -le 5 -and -not $copied; $try++) {
    try { Copy-Item -LiteralPath (Join-Path $Job 'cdcs.exe') -Destination $exe -Force -ErrorAction Stop; $copied = $true }
    catch { "copy $try failed: $_"; Start-Sleep -Seconds 2 }
}
if (-not $copied) { "FAIL cdcs.exe could not be copied"; exit 1 }
$script:failed = 0
# $Stream is the one the text must be on: 'out' or 'err'. With $Exact the whole of it is $WantText.
function Check([string]$Name, [int]$WantCode, [string]$Stream, [string]$WantText, [string[]]$Arguments, [switch]$Exact) {
    $said = @{ out = @(); err = @() }
    # A code no check wants: a program that does not start leaves it there.
    $global:LASTEXITCODE = -999
    try {
        '' | & $exe @Arguments 2>&1 | ForEach-Object {
            if ($_ -is [System.Management.Automation.ErrorRecord]) { $said.err += $_.Exception.Message } else { $said.out += "$_" }
        }
    } catch { $said.err += "$_" }
    $code = $global:LASTEXITCODE
    $text = ($said[$Stream] -join "`n").Trim()
    $found = if ($Exact) { $text -ceq $WantText } else { $text.Contains($WantText) }
    $ok = ($code -eq $WantCode) -and $found
    if (-not $ok) { $script:failed++ }
    '{0} {1}: exit {2}: out [{3}] err [{4}]' -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $Name, $code, ($said.out -join "`n"), ($said.err -join "`n")
}
$models = Join-Path $work ('models ' + [char]0x00E4)
Check 'version' 0 'out' "cdcs $version" @('--version') -Exact
Check 'help' 0 'out' 'usage: cdcs' @('--help')
Check 'list' 0 'out' 't-decision-1-0.8b-q8' @('--list')
Check 'unknown model' 2 'err' 'no model' @('--model', 'nope')
Check 'missing model' 2 'err' 'fetch it first' @('--model', 't-decision-1-0.8b-q8', '--models', $models)
"checks failed: $script:failed"
exit $script:failed
