#!/usr/bin/env python3
# @tomoyo.title Decode JWT Payload
# @tomoyo.keyword jwt
# @tomoyo.description Base64URL-decode JWT header, claims, and expiry timestamp locally
# @tomoyo.mode inline
# @tomoyo.arg token
import base64
import datetime as dt
import json
import os
import sys


def b64url_json(segment: str):
    padded = segment + ("=" * ((4 - len(segment) % 4) % 4))
    raw = base64.urlsafe_b64decode(padded.encode("ascii"))
    return json.loads(raw.decode("utf-8", errors="replace"))


token = (os.environ.get("TOMOYO_ARG") or (sys.argv[1] if len(sys.argv) > 1 else "")).strip()
if not token:
    clip = (os.environ.get("TOMOYO_CLIPBOARD") or "").strip()
    if clip.count(".") == 2 and clip.startswith("eyJ"):
        token = clip
if token.lower().startswith("bearer "):
    token = token[7:].strip()

parts = token.split(".")
if len(parts) < 2 or not parts[0] or not parts[1]:
    print("Paste or pass a JWT token\tUsage: jwt eyJhbGciOi... (or copy JWT to clipboard)\t")
    sys.exit(0)

try:
    header = b64url_json(parts[0])
    claims = b64url_json(parts[1])
except Exception as exc:
    print(f"Invalid JWT encoding\t{exc}\t")
    sys.exit(0)

compact_claims = json.dumps(claims, ensure_ascii=False, separators=(",", ":"))
alg = header.get("alg", "?")
sub = claims.get("sub") or claims.get("email") or "(no sub)"
print(f"sub: {sub} (alg={alg})\tEnter copies compact JSON claims\t{compact_claims}")
for ts_key in ("exp", "iat", "nbf"):
    val = claims.get(ts_key)
    if isinstance(val, (int, float)):
        iso = dt.datetime.fromtimestamp(val, tz=dt.timezone.utc).isoformat()
        print(f"{ts_key}: {iso}\tUnix={int(val)}\t{iso}")
print(f"Header: {json.dumps(header, ensure_ascii=False)}\tJWT JOSE Header\t{json.dumps(header, ensure_ascii=False)}")
