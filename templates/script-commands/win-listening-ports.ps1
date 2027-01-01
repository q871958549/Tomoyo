# @tomoyo.title Windows Listening Ports
# @tomoyo.keyword wport
# @tomoyo.description List local listening TCP ports with owning process names and PIDs
# @tomoyo.mode inline
# @tomoyo.arg port
param([string]$Arg = "")

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$filter = if ($env:TOMOYO_ARG) { $env:TOMOYO_ARG.Trim() } elseif ($Arg) { $Arg.Trim() } else { "" }

try {
    $conns = Get-NetTCPConnection -State Listen -ErrorAction Stop |
        Sort-Object LocalPort -Unique
    $matched = 0
    foreach ($c in $conns) {
        $port = "$($c.LocalPort)"
        $proc = Get-Process -Id $c.OwningProcess -ErrorAction SilentlyContinue
        $pname = if ($proc) { $proc.ProcessName } else { "PID $($c.OwningProcess)" }
        $line = "$port · $pname`t$($c.LocalAddress):$port (PID $($c.OwningProcess))`t$port"
        if (-not $filter -or $line.IndexOf($filter, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Write-Output $line
            $matched++
            if ($matched -ge 20) { break }
        }
    }
    if ($matched -eq 0) {
        Write-Output "No listening ports matched '$filter'`tTry clearing the port filter`t"
    }
} catch {
    Write-Output "Unable to query TCP listeners`t$($_.Exception.Message)`t"
}
