# Package the output of `just app build-windows <flavor> --release` with
# MakeAppx from the Windows SDK. The Microsoft Store signs the MSIX, so
# this script leaves the package unsigned. It prints the package size and
# the manifest from inside the package.
#
#   windows-msix.ps1 <flavor> <build number> <work dir> <msix>
#
# Fill in `windows/msix/AppxManifest.xml` with the Store identity from
# `windows/msix/<flavor>.json` and the package version. The Store rejects a
# first version component of 0 and serves the highest version. Use the
# increasing build number first, then the app's major and minor versions,
# then the 0 reserved by the Store. The result is `<build>.X.Y.0`.
#
# The work directory holds the input files in `layout` and the contents of
# the finished package in `unpacked`.

param(
  [Parameter(Mandatory)] [ValidateSet("staging", "prod")] [string] $Flavor,
  [Parameter(Mandatory)] [ValidateRange(1, 65535)] [int] $BuildNumber,
  [Parameter(Mandatory)] [string] $WorkDir,
  [Parameter(Mandatory)] [string] $Msix
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$msixDir = Join-Path $PSScriptRoot windows msix
$release = Join-Path $PSScriptRoot build windows x64 runner Release

# MakeAppx from the newest Windows SDK.
$bin = Join-Path ${env:ProgramFiles(x86)} "Windows Kits" 10 bin
$pattern = Join-Path $bin * x64 makeappx.exe
$makeappx = Get-ChildItem $pattern -ErrorAction Ignore |
  Where-Object { $_.Directory.Parent.Name -as [version] } |
  Sort-Object { [version] $_.Directory.Parent.Name } |
  Select-Object -Last 1
if (-not $makeappx) {
  throw "Install a Windows SDK with x64 MakeAppx. No makeappx.exe found in $bin\<version>\x64"
}
"MakeAppx: $($makeappx.FullName), $($makeappx.VersionInfo.FileVersion)"

# Use placeholders until the product is registered in Partner Center.
$identity = Get-Content -Raw (Join-Path $msixDir "$Flavor.json") |
  ConvertFrom-Json
if ($identity.Name -match "PLACEHOLDER" -or
  $identity.Publisher -eq "CN=00000000-0000-0000-0000-000000000000") {
  "::warning::$Flavor's placeholder identity: not for upload"
}

# X and Y of pubspec.yaml's `version: X.Y.Z+N`.
$pubspec = Get-Content (Join-Path $PSScriptRoot pubspec.yaml)
$match = $pubspec | Select-String "^version: (\d+)\.(\d+)\.\d+\+" |
  Select-Object -First 1
if (-not $match) { throw "Expected a version in X.Y.Z+N format in pubspec.yaml" }
$x = [int] $match.Matches[0].Groups[1].Value
$y = [int] $match.Matches[0].Groups[2].Value
if ($x -gt 65535 -or $y -gt 65535) {
  throw "The app version starts with $x.$y. The Store limits each component to 65535."
}
$version = "$BuildNumber.$x.$y.0"

# Copy the release build and logos. The framework named in the manifest
# supplies the Visual C++ runtime DLLs, so omit them from the package.
$layout = Join-Path $WorkDir layout
Remove-Item -Recurse -Force $layout -ErrorAction Ignore
New-Item -ItemType Directory -Force $WorkDir | Out-Null
Copy-Item -Recurse $release $layout
Copy-Item -Recurse (Join-Path $msixDir Assets) (Join-Path $layout Assets)
$runtime = "concrt140*.dll", "msvcp140*.dll", "vcruntime140*.dll"
Get-ChildItem -Recurse $layout -Include $runtime | ForEach-Object {
  "Omitting Visual C++ runtime DLL $($_.Name)"
  Remove-Item $_
}

[xml] $manifest = Get-Content -Raw (Join-Path $msixDir AppxManifest.xml)
$package = $manifest.Package
$package.Identity.SetAttribute("Name", $identity.Name)
$package.Identity.SetAttribute("Publisher", $identity.Publisher)
$package.Identity.SetAttribute("Version", $version)
$package.Properties["DisplayName"].InnerText = $identity.DisplayName
$package.Properties["PublisherDisplayName"].InnerText =
  $identity.PublisherDisplayName
$package.Applications.Application["uap:VisualElements"].SetAttribute(
  "DisplayName", $identity.DisplayName)
$manifest.Save((Join-Path $layout AppxManifest.xml))

# The Store requires SHA-256 block hashes. Unpack the result to print the
# manifest from the MSIX.
& $makeappx.FullName pack /v /o /h SHA256 /d $layout /p $Msix
if ($LASTEXITCODE) { throw "MakeAppx pack failed with exit code $LASTEXITCODE" }
$unpacked = Join-Path $WorkDir unpacked
Remove-Item -Recurse -Force $unpacked -ErrorAction Ignore
& $makeappx.FullName unpack /o /p $Msix /d $unpacked
if ($LASTEXITCODE) { throw "MakeAppx unpack failed with exit code $LASTEXITCODE" }
"$Msix, version $version, $((Get-Item $Msix).Length) bytes, with:"
Get-Content (Join-Path $unpacked AppxManifest.xml)
