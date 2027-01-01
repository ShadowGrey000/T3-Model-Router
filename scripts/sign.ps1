<#
.SYNOPSIS
  Signs release files when a code signing certificate is set up. Without one it does nothing.
.DESCRIPTION
  Set ROUTER_SIGN_THUMBPRINT to the thumbprint of a code signing certificate in your Windows
  certificate store, or in the store of its hardware key, and build the release as usual.
  The time stamp keeps a signature valid after the certificate ends. It sends only a hash.
#>
param(
    [Parameter(Mandatory)][string[]]$File,
    [string]$Thumbprint = $env:ROUTER_SIGN_THUMBPRINT,
    [Security.Cryptography.X509Certificates.X509Certificate2]$Certificate,
    [string]$TimestampServer = 'http://timestamp.digicert.com'
)
$ErrorActionPreference = 'Stop'
if (!$Certificate) {
    if (!$Thumbprint) {
        Write-Host 'Not signed: ROUTER_SIGN_THUMBPRINT is not set.'
        return
    }
    $wanted = $Thumbprint -replace '\s'
    $Certificate = Get-ChildItem Cert:\CurrentUser\My, Cert:\LocalMachine\My -CodeSigningCert |
        Where-Object { $_.Thumbprint -eq $wanted } | Select-Object -First 1
    if (!$Certificate) { throw "No code signing certificate has the thumbprint $wanted" }
}
foreach ($path in $File) {
    $result = Set-AuthenticodeSignature -FilePath $path -Certificate $Certificate -HashAlgorithm SHA256 -TimestampServer $TimestampServer -IncludeChain NotRoot
    if ($result.Status -ne 'Valid') { throw "$path was not signed: $($result.StatusMessage)" }
    Write-Host "Signed $path"
}
