#!/usr/bin/env python3
# @tomoyo.title LAN IP & Host Info
# @tomoyo.keyword myip
# @tomoyo.description Show primary local LAN IPv4 address, hostname, and OS kernel release
# @tomoyo.mode inline
import platform
import socket

hostname = socket.gethostname()
primary_ip = ""
try:
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.connect(("192.0.2.1", 80))
        primary_ip = sock.getsockname()[0]
except OSError:
    primary_ip = ""

if primary_ip:
    print(f"{primary_ip}\tPrimary LAN IPv4 (Enter to copy)\t{primary_ip}")

try:
    seen = {primary_ip} if primary_ip else set()
    for info in socket.getaddrinfo(hostname, None, socket.AF_INET):
        addr = info[4][0]
        if addr and addr not in seen and not addr.startswith("127."):
            seen.add(addr)
            print(f"{addr}\tHost IPv4 · {hostname}\t{addr}")
except OSError:
    pass

print(f"{hostname}\tHostname (Enter to copy)\t{hostname}")
os_info = f"{platform.system()} {platform.release()} ({platform.machine()})"
print(f"{os_info}\tOperating System\t{os_info}")
