# Signs one file when a code-signing certificate is configured:
#   INZONE_SIGN_CERT   path to a .pfx (or a certificate thumbprint in the
#                      current user's store, which signtool also accepts)
#   INZONE_SIGN_PASS   its password, if the pfx has one
# Without a certificate it says so and does nothing, so ordinary builds stay
# unsigned. A timestamp needs the network; a signed file stays valid after
# the certificate expires only with one.
param([Parameter(Mandatory = $true)][string]$File)

$ErrorActionPreference = "Stop"
$cert = $env:INZONE_SIGN_CERT
$pass = $env:INZONE_SIGN_PASS

if (-not $File -or -not (Test-Path $File)) { throw "Nothing to sign at $File" }
if (-not $cert) {
    Write-Host "No signing certificate (INZONE_SIGN_CERT): $(Split-Path -Leaf $File) stays unsigned."
    return
}

$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } |
    Sort-Object FullName -Descending |
    Select-Object -First 1 -ExpandProperty FullName
if (-not $signtool) { throw "signtool.exe was not found in the Windows SDK" }

$signArgs = @("sign", "/fd", "SHA256")
if (Test-Path $cert) {
    $signArgs += @("/f", $cert)
    if ($pass) { $signArgs += @("/p", $pass) }
} else {
    # A thumbprint in the current user's store.
    $signArgs += @("/sha1", $cert)
}
$signArgs += @("/tr", "http://timestamp.digicert.com", "/td", "SHA256", $File)

& $signtool @signArgs
if ($LASTEXITCODE -ne 0) { throw "Signing $(Split-Path -Leaf $File) failed" }
& $signtool verify /pa /q $File
if ($LASTEXITCODE -ne 0) {
    # A self-signed certificate signs correctly but has no trusted chain, so
    # only the trust check fails. Anything else (a hash mismatch, no
    # signature) is a real failure.
    $sig = Get-AuthenticodeSignature -FilePath $File
    $untrusted = @(
        [System.Management.Automation.SignatureStatus]::NotTrusted,
        [System.Management.Automation.SignatureStatus]::UnknownError
    )
    if ($sig.SignerCertificate -and $untrusted -contains $sig.Status) {
        Write-Host "Signed, but the certificate is not trusted on this machine (expected for a self-signed test certificate): $(Split-Path -Leaf $File)"
        return
    }
    throw "The signature on $(Split-Path -Leaf $File) does not verify: $($sig.Status)"
}
Write-Host "Signed: $(Split-Path -Leaf $File)"
