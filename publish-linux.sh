#!/usr/bin/env bash
# publish-linux.sh
# Builds the single-file RoslynRust Linux (x64) Release: dist/RoslynRust-linux-x64.
# The binary embeds a self-contained linux-x64 publish of RoslynRust.Core.Host, so it
# runs on Linux machines without .NET installed. On first launch the host is extracted
# once to ${XDG_CACHE_HOME:-$HOME/.cache}/RoslynRust/bundled-host/<hash>/ and reused.
#
# Usage:  bash publish-linux.sh
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ide="$root/RoslynRust.Ide"
host_proj="$root/RoslynRust.Core.Host/RoslynRust.Core.Host.csproj"
stage="$root/dist/embedded-host-linux-x64"
archive="$root/dist/embedded-host-linux-x64.zip"
out="$root/dist/RoslynRust-linux-x64"
rid="${ROSLYNRUST_LINUX_RID:-linux-x64}"

echo "==> Publishing RoslynRust.Core.Host (self-contained $rid)"
rm -rf "$stage" "$archive"
mkdir -p "$stage/host"
# PublishSingleFile must stay false: Roslyn scripting loads the BCL assemblies from disk.
dotnet publish "$host_proj" -c Release -r "$rid" --self-contained true \
    -p:PublishSingleFile=false -p:PublishTrimmed=false -o "$stage/host" >/dev/null
find "$stage/host" -name '*.pdb' -delete
chmod 755 "$stage/host/RoslynRust.Core.Host"

nw="$root/RoslynRust.Core.Host/Assets/northwind.db"
if [ -f "$nw" ]; then
    mkdir -p "$stage/Assets"
    cp "$nw" "$stage/Assets/northwind.db"
else
    echo "warning: northwind.db not found at $nw" >&2
fi

echo "==> Creating embedded host archive (preserving Unix permissions)"
if command -v zip >/dev/null 2>&1; then
    (cd "$stage" && zip -q -r -9 "$archive" .)
else
    # Python's zipfile keeps the executable bits in the stored Unix mode.
    (cd "$stage" && python3 -c 'import os, sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for d, _, files in os.walk("."):
        for f in files:
            z.write(os.path.join(d, f))
' "$archive")
fi

echo "==> Building RoslynRust.Ide (Release, embedded host)"
(
    cd "$ide"
    CARGO_INCREMENTAL=0 ROSLYNRUST_EMBEDDED_HOST_ZIP="$archive" cargo build --release --features embedded-host
)
built="$ide/target/release/roslynrust-ide"
[ -f "$built" ] || { echo "Release binary not found: $built" >&2; exit 1; }
mkdir -p "$root/dist"
cp "$built" "$out"
chmod 755 "$out"

echo "==> Smoke test: --extract-host-only / --print-host-path"
host_path="$("$out" --extract-host-only)"
echo "host: $host_path"
[ -x "$host_path" ] || { echo "extracted host is not executable: $host_path" >&2; exit 1; }
printed="$("$out" --print-host-path)"
[ "$printed" = "$host_path" ] || { echo "--print-host-path mismatch: $printed" >&2; exit 1; }

ls -l "$out"
