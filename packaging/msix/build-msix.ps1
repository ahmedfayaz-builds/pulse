<#
.SYNOPSIS
  Builds the Microsoft Store MSIX package for Pulse from release binaries.

.DESCRIPTION
  Copies pulse-ui.exe and pulse-cli.exe with the logo assets into a package
  layout, fills in AppxManifest.xml and packs it with makeappx. The package is
  left unsigned: the Microsoft Store signs it after certification.

  The identity values come from Partner Center > Pulse > Product identity
  (Package/Identity/Name, Package/Identity/Publisher and
  Package/Properties/PublisherDisplayName) and must match exactly. The display
  name must be the app name you reserved (STORE_DISPLAY_NAME, default Pulse).

  To try the layout on your own PC before submitting (needs Developer Mode):
    Add-AppxPackage -Register dist\msix-layout\AppxManifest.xml
  and remove it again with:
    Get-AppxPackage *Pulse* | Remove-AppxPackage

.PARAMETER UiExe / CliExe
  Paths to the release builds of pulse-ui.exe and pulse-cli.exe.

.PARAMETER Version
  Package version as major.minor.patch. Defaults to the pulse-ui crate version.
  The Store needs a major version of 1 or higher.

.PARAMETER ForStore
  Fail unless the identity values are real and the version is Store-valid.
#>
param(
  [string] $UiExe = 'target/release/pulse-ui.exe',
  [string] $CliExe = 'target/release/pulse-cli.exe',
  [string] $IdentityName = $env:STORE_IDENTITY_NAME,
  [string] $Publisher = $env:STORE_PUBLISHER,
  [string] $PublisherDisplayName = $env:STORE_PUBLISHER_DISPLAY_NAME,
  [string] $DisplayName = $(if ($env:STORE_DISPLAY_NAME) { $env:STORE_DISPLAY_NAME } else { 'Pulse' }),
  [string] $Version,
  [string] $OutDir = 'dist',
  [switch] $ForStore
)

$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot

if (-not $Version) {
  $pkgid = cargo pkgid -p pulse-ui
  $Version = ($pkgid -split '[#@]')[-1]
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version '$Version' is not major.minor.patch" }
$parts = $Version.Split('.') | ForEach-Object { [int]$_ }
if ($parts | Where-Object { $_ -gt 65535 }) { throw "Version parts must be 65535 or less" }
# The fourth part is reserved for the Store and must be 0.
$packageVersion = "$Version.0"

$placeholders = $false
if (-not $IdentityName) { $IdentityName = 'AhmedFayaz.Pulse.Test'; $placeholders = $true }
if (-not $Publisher) { $Publisher = 'CN=Pulse Test Publisher'; $placeholders = $true }
if (-not $PublisherDisplayName) { $PublisherDisplayName = 'Ahmed Fayaz'; $placeholders = $true }

if ($ForStore) {
  if ($placeholders) { throw 'Set STORE_IDENTITY_NAME, STORE_PUBLISHER and STORE_PUBLISHER_DISPLAY_NAME from Partner Center first.' }
  if ($parts[0] -lt 1) { throw "The Store rejects version $packageVersion because the major version is 0. Bump Pulse to 1.0.0 or later." }
} elseif ($placeholders -or $parts[0] -lt 1) {
  Write-Warning 'Building a test package (placeholder identity or 0.x version). Do not upload it to the Store.'
}

foreach ($f in @($UiExe, $CliExe)) { if (-not (Test-Path $f)) { throw "Missing $f. Build with: cargo build --release -p pulse-ui -p pulse-cli" } }

function Find-SdkTool([string] $name) {
  $cmd = Get-Command $name -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
  $found = Get-ChildItem $kits -Recurse -Filter $name -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } |
    Sort-Object FullName -Descending | Select-Object -First 1
  if ($found) { return $found.FullName }
  throw "$name not found. Install the Windows SDK."
}

$layout = Join-Path $OutDir 'msix-layout'
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $layout 'Assets') | Out-Null

Copy-Item $UiExe (Join-Path $layout 'pulse-ui.exe')
Copy-Item $CliExe (Join-Path $layout 'pulse-cli.exe')
Copy-Item (Join-Path $here 'Assets\*.png') (Join-Path $layout 'Assets')

$esc = { param($v) [System.Security.SecurityElement]::Escape($v) }
$manifest = Get-Content (Join-Path $here 'AppxManifest.xml') -Raw
$manifest = $manifest.Replace('{{IDENTITY_NAME}}', (& $esc $IdentityName))
$manifest = $manifest.Replace('{{PUBLISHER}}', (& $esc $Publisher))
$manifest = $manifest.Replace('{{PUBLISHER_DISPLAY_NAME}}', (& $esc $PublisherDisplayName))
$manifest = $manifest.Replace('{{DISPLAY_NAME}}', (& $esc $DisplayName))
$manifest = $manifest.Replace('{{VERSION}}', $packageVersion)
if ($manifest -match '\{\{') { throw 'AppxManifest.xml still has unfilled {{...}} values' }
Set-Content -Path (Join-Path $layout 'AppxManifest.xml') -Value $manifest -Encoding UTF8

$makeappx = Find-SdkTool 'makeappx.exe'
$msix = Join-Path $OutDir "Pulse_${packageVersion}_x64.msix"
& $makeappx pack /o /d $layout /p $msix
if ($LASTEXITCODE -ne 0) { throw "makeappx failed with exit code $LASTEXITCODE" }

Write-Host "Built $msix (version $packageVersion, identity $IdentityName)"
if ($env:GITHUB_OUTPUT) {
  "msix=$msix" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
  "test_build=$([bool]($placeholders -or $parts[0] -lt 1))".ToLower() | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
}
