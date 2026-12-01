# Tomoyo Repository Hygiene & Anti-Bloat Gate (Single-Source Wrapper)
# Delegates to scripts/check_hygiene.mjs so Windows & Linux CI and local hooks run identical checks.

param(
    [int]$MaxLines = 450,
    [int]$WarnLines = 380,
    [int]$MaxSoftWarnings = 52,
    [switch]$CheckBinaries
)

$ErrorActionPreference = "Stop"
$nodeCmd = Get-Command node -ErrorAction SilentlyContinue
if (-not $nodeCmd) {
    Write-Host "[FAIL] Node.js is required to execute scripts/check_hygiene.mjs" -ForegroundColor Red
    exit 1
}

$argList = @(
    "scripts/check_hygiene.mjs",
    "--max-lines=$MaxLines",
    "--warn-lines=$WarnLines",
    "--max-soft-warnings=$MaxSoftWarnings"
)
if ($CheckBinaries) {
    $argList += "--check-binaries"
}

& $nodeCmd.Source @argList
exit $LASTEXITCODE
