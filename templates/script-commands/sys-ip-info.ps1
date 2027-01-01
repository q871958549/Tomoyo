# @tomoyo.title Local & Host IP Info
# @tomoyo.keyword ipinfo
# @tomoyo.description Inspect local IPv4/IPv6 network addresses or resolve a hostname
# @tomoyo.mode inline
# @tomoyo.arg hostname
param([string]$Arg = "")

$target = if ($env:TOMOYO_ARG) { $env:TOMOYO_ARG.Trim() } elseif ($Arg) { $Arg.Trim() } else { "" }
$hostName = if ($target) { $target } else { [System.Net.Dns]::GetHostName() }

try {
    $addrs = [System.Net.Dns]::GetHostAddresses($hostName) |
        Where-Object { -not $_.IsIPv6LinkLocal } |
        Select-Object -First 12
    if (-not $addrs) {
        Write-Output "No IP addresses resolved`tHost: $hostName`t$hostName"
        exit 0
    }
    foreach ($ip in $addrs) {
        $text = $ip.IPAddressToString
        $fam = if ($ip.AddressFamily -eq [System.Net.Sockets.AddressFamily]::InterNetworkV6) { "IPv6" } else { "IPv4" }
        Write-Output "$text`t$fam · $hostName (Enter to copy)`t$text"
    }
} catch {
    Write-Output "DNS lookup failed for $hostName`t$($_.Exception.Message)`t$hostName"
}
