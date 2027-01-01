#!/usr/bin/env python3
# @tomoyo.title Hash Calculator
# @tomoyo.keyword sha
# @tomoyo.description Compute SHA-256, SHA-1, and MD5 digests for input text or clipboard content
# @tomoyo.mode inline
# @tomoyo.arg text
import hashlib
import os
import sys

raw = os.environ.get("TOMOYO_ARG")
if not raw and len(sys.argv) > 1:
    raw = sys.argv[1]
if not raw:
    raw = os.environ.get("TOMOYO_CLIPBOARD") or ""

if not raw:
    print("Enter text to hash\tUsage: sha <text> (or copy text to clipboard)\t")
    sys.exit(0)

data = raw.encode("utf-8")
preview = raw.replace("\n", " ").replace("\t", " ")[:40]
for label, fn in (("SHA-256", hashlib.sha256), ("SHA-1", hashlib.sha1), ("MD5", hashlib.md5)):
    digest = fn(data).hexdigest()
    print(f"{label}: {digest}\tInput: {preview} (Enter to copy)\t{digest}")
