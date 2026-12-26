
# publish-release.ps1
# Builds the single-file RoslynRust Release and places it in D:\Release\RoslynRust.exe.
# The exe embeds a self-contained win-x64 publish of RoslynRust.Core.Host, so it runs on
# Windows machines without .NET installed. On first launch the host is extracted once to
# %LOCALAPPDATA%\RoslynRust\bundled-host\<hash>\ and reused afterwards.
#
# Usage:  powershell -ExecutionPolicy Bypass -File .\publish-release.ps1

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ide = Join-Path $root "RoslynRust.Ide"
$hostProj = Join-Path $root "RoslynRust.Core.Host\RoslynRust.Core.Host.csproj"
$stage = Join-Path $root "dist\embedded-host"
$archive = Join-Path $root "dist\embedded-host.zip"
$releaseDir = "D:\Release"
$releaseExe = Join-Path $releaseDir "RoslynRust.exe"

Write-Host "==> Publishing RoslynRust.Core.Host (self-contained win-x64)"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $stage "host") | Out-Null
# PublishSingleFile must stay false: Roslyn scripting loads the BCL assemblies from disk.
dotnet publish $hostProj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=false -p:PublishTrimmed=false -o (Join-Path $stage "host") | Out-Null
if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed ($LASTEXITCODE)" }
Get-ChildItem (Join-Path $stage "host") -Filter *.pdb -Recurse | Remove-Item -Force

$nw = Join-Path $root "RoslynRust.Core.Host\Assets\northwind.db"
if (Test-Path $nw) {
    $nwDir = Join-Path $stage "Assets"
    New-Item -ItemType Directory -Force $nwDir | Out-Null
    Copy-Item $nw (Join-Path $nwDir "northwind.db") -Force
} else {
    Write-Warning "northwind.db not found at $nw"
}

Write-Host "==> Creating embedded host archive"
if (Test-Path $archive) { Remove-Item $archive -Force }
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $archive -CompressionLevel Optimal

Write-Host "==> Building RoslynRust.Ide (Release, embedded host)"
Push-Location $ide
$prevIncremental = $env:CARGO_INCREMENTAL
$prevZip = $env:ROSLYNRUST_EMBEDDED_HOST_ZIP
$prevTarget = $env:CARGO_TARGET_DIR
try {
    $env:CARGO_INCREMENTAL = "0"
    $env:ROSLYNRUST_EMBEDDED_HOST_ZIP = $archive
    Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    cargo build --release --features embedded-host
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release --features embedded-host failed ($LASTEXITCODE)" }
} finally {
    $env:CARGO_INCREMENTAL = $prevIncremental
    $env:ROSLYNRUST_EMBEDDED_HOST_ZIP = $prevZip
    if ($prevTarget) { $env:CARGO_TARGET_DIR = $prevTarget }
    Pop-Location
}

$built = Join-Path $ide "target\release\roslynrust-ide.exe"
if (-not (Test-Path $built)) { throw "Release exe not found: $built" }
New-Item -ItemType Directory -Force $releaseDir | Out-Null
Copy-Item $built $releaseExe -Force
$item = Get-Item $releaseExe
Write-Host ("Release: {0}  ({1:N1} MB)  {2}" -f $item.FullName, ($item.Length / 1MB), $item.LastWriteTime)
