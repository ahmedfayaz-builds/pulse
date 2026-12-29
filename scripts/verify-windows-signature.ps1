<#
.SYNOPSIS
  Checks that Windows executables carry an Authenticode signature with a timestamp.

.PARAMETER Files
  The .exe files to check.

.PARAMETER RequireTrusted
  Fail unless Windows trusts the signature (Status = Valid). Leave it off for
  test signatures, which chain to a test root that Windows does not trust.
#>
param(
  [Parameter(Mandatory = $true)] [string[]] $Files,
  [switch] $RequireTrusted
)

$ErrorActionPreference = 'Stop'
$failed = $false

foreach ($f in $Files) {
  $sig = Get-AuthenticodeSignature -FilePath $f
  if (-not $sig.SignerCertificate) {
    Write-Host "::error::$f is not signed"
    $failed = $true
    continue
  }
  Write-Host "$f"
  Write-Host "  status:     $($sig.Status) $($sig.StatusMessage)"
  Write-Host "  signer:     $($sig.SignerCertificate.Subject)"
  Write-Host "  thumbprint: $($sig.SignerCertificate.Thumbprint)"
  if ($sig.TimeStamperCertificate) {
    Write-Host "  timestamp:  $($sig.TimeStamperCertificate.Subject)"
  } else {
    Write-Host "::error::$f has no timestamp, so its signature would stop working when the certificate expires"
    $failed = $true
  }
  if ($RequireTrusted -and $sig.Status -ne 'Valid') {
    Write-Host "::error::$f signature is not trusted by Windows ($($sig.Status))"
    $failed = $true
  }
}

if ($failed) { exit 1 }
