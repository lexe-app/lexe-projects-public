# Packs the Windows app that `just app build-windows <flavor> --release`
# built into an MSIX package for the Microsoft Store, unsigned, as the Store
# signs it, with MakeAppx from the machine's Windows SDK. Then it prints the
# package's size and its manifest as packed.
#
#   windows-msix.ps1 <flavor> <build number> <work dir> <msix>
#
# The manifest is `windows/msix/AppxManifest.xml`, filled in with the
# identity of the flavor's Store product, from `windows/msix/<flavor>.json`,
# and a version. The Store refuses a version whose first part is 0, which the
# app's is before 1.0, and serves the highest. So the version starts with the
# build number, which rises with each build of the flavor, then the app's X
# and Y, then the 0 that the Store reserves: `<build>.X.Y.0`.
#
# The work dir receives the files packed, in `layout`, and the package
# unpacked again, in `unpacked`.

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
  throw "No makeappx.exe in $bin\<version>\x64: no Windows SDK is installed"
}
"MakeAppx: $($makeappx.FullName), $($makeappx.VersionInfo.FileVersion)"

# The flavor's identity, which holds placeholders until Partner Center has
# the product.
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
if (-not $match) { throw "No version: X.Y.Z+N in pubspec.yaml" }
$x = [int] $match.Matches[0].Groups[1].Value
$y = [int] $match.Matches[0].Groups[2].Value
if ($x -gt 65535 -or $y -gt 65535) {
  throw "The Store takes no version part over 65535: $x.$y"
}
$version = "$BuildNumber.$x.$y.0"

# The release build and the logos, without the Visual C++ runtime's DLLs,
# which the package takes from its framework instead, as its manifest says.
$layout = Join-Path $WorkDir layout
Remove-Item -Recurse -Force $layout -ErrorAction Ignore
New-Item -ItemType Directory -Force $WorkDir | Out-Null
Copy-Item -Recurse $release $layout
Copy-Item -Recurse (Join-Path $msixDir Assets) (Join-Path $layout Assets)
$runtime = "concrt140*.dll", "msvcp140*.dll", "vcruntime140*.dll"
Get-ChildItem -Recurse $layout -Include $runtime | ForEach-Object {
  "Left out: $($_.Name)"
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

# Packed with SHA-256 block hashes, as the Store requires, then unpacked
# again, so that the manifest printed is the one packed.
& $makeappx.FullName pack /v /o /h SHA256 /d $layout /p $Msix
if ($LASTEXITCODE) { throw "MakeAppx pack failed with $LASTEXITCODE" }
$unpacked = Join-Path $WorkDir unpacked
Remove-Item -Recurse -Force $unpacked -ErrorAction Ignore
& $makeappx.FullName unpack /o /p $Msix /d $unpacked
if ($LASTEXITCODE) { throw "MakeAppx unpack failed with $LASTEXITCODE" }
"$Msix, version $version, $((Get-Item $Msix).Length) bytes, with:"
Get-Content (Join-Path $unpacked AppxManifest.xml)
