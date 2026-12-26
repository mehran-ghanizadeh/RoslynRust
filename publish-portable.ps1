
# publish-portable.ps1
# Builds a portable, self-contained Windows (win-x64) package of RoslynRust.Ide + RoslynRust.Core.Host.
# The result runs on machines that do not have .NET installed.
#
#   dist\RoslynRust-win-x64\
#     roslynrust-ide.exe
#     host\RoslynRust.Core.Host.exe   (self-contained, NOT single-file)
#     Assets\northwind.db   (Northwind sample database, found by the host)
#   dist\RoslynRust-win-x64.zip
#
# Usage:  powershell -ExecutionPolicy Bypass -File .\publish-portable.ps1

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ide = Join-Path $root "RoslynRust.Ide"
$hostProj = Join-Path $root "RoslynRust.Core.Host\RoslynRust.Core.Host.csproj"
$dist = Join-Path $root "dist"
$pkg = Join-Path $dist "RoslynRust-win-x64"
$zip = Join-Path $dist "RoslynRust-win-x64.zip"

Write-Host "==> Building RoslynRust.Ide (Release)"
Push-Location $ide
try {
    $prevIncremental = $env:CARGO_INCREMENTAL
    $env:CARGO_INCREMENTAL = "0"
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed ($LASTEXITCODE)" }
} finally {
    $env:CARGO_INCREMENTAL = $prevIncremental
    Pop-Location
}
$ideExe = Join-Path $ide "target\release\roslynrust-ide.exe"
if (-not (Test-Path $ideExe)) { throw "Release exe not found: $ideExe" }

Write-Host "==> Publishing RoslynRust.Core.Host (self-contained win-x64)"
if (Test-Path $pkg) { Remove-Item $pkg -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $pkg "host") | Out-Null
# PublishSingleFile must stay false: Roslyn scripting loads the BCL assemblies from disk.
dotnet publish $hostProj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=false -p:PublishTrimmed=false -o (Join-Path $pkg "host")
if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed ($LASTEXITCODE)" }

Copy-Item $ideExe (Join-Path $pkg "roslynrust-ide.exe") -Force

$nw = Join-Path $root "RoslynRust.Core.Host\Assets\northwind.db"
if (Test-Path $nw) {
    $nwDir = Join-Path $pkg "Assets"
    New-Item -ItemType Directory -Force $nwDir | Out-Null
    Copy-Item $nw (Join-Path $nwDir "northwind.db") -Force
} else {
    Write-Warning "northwind.db not found at $nw; Northwind sample will need the DB in %APPDATA%\RoslynRust"
}

# Drop debug symbols from the portable package.
Get-ChildItem (Join-Path $pkg "host") -Filter *.pdb -Recurse | Remove-Item -Force

Write-Host "==> Creating zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $pkg -DestinationPath $zip -CompressionLevel Optimal

$folderBytes = (Get-ChildItem $pkg -Recurse -File | Measure-Object Length -Sum).Sum
$zipBytes = (Get-Item $zip).Length
Write-Host ("Package: {0}  ({1:N1} MB)" -f $pkg, ($folderBytes / 1MB))
Write-Host ("Zip:     {0}  ({1:N1} MB)" -f $zip, ($zipBytes / 1MB))
