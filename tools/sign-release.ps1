# Authenticode-sign the two release binaries before they are uploaded.
# A timestamp keeps the signature valid after the certificate expires.
#
# Certificate in the Windows store:
#   $env:SIGN_THUMBPRINT = "<sha1 thumbprint>"
#   powershell -File tools\sign-release.ps1
#
# Azure Trusted Signing:
#   $env:SIGN_METADATA = "C:\path\metadata.json"
#   $env:SIGN_DLIB = "C:\path\Azure.CodeSigning.Dlib.dll"
#   powershell -File tools\sign-release.ps1

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$release = Join-Path $root "rust\target\release"
$files = @(
    (Join-Path $release "bash-setup.exe"),
    (Join-Path $release "BASH.exe")
)

foreach ($file in $files) {
    if (-not (Test-Path -LiteralPath $file)) {
        throw "Missing $file. Build first: cd rust; cargo build --release"
    }
}

function Find-SignTool {
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    if (-not (Test-Path -LiteralPath $kits)) {
        throw "Windows SDK not found. Install the Windows SDK so signtool.exe is available."
    }
    $tool = Get-ChildItem -Path $kits -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64\\signtool.exe$' } |
        Sort-Object FullName -Descending |
        Select-Object -First 1
    if (-not $tool) {
        throw "signtool.exe not found under $kits."
    }
    return $tool.FullName
}

$signtool = Find-SignTool
$thumbprint = $env:SIGN_THUMBPRINT
$metadata = $env:SIGN_METADATA
$dlib = $env:SIGN_DLIB

if ($metadata -and $dlib) {
    if (-not (Test-Path -LiteralPath $metadata)) { throw "SIGN_METADATA file not found: $metadata" }
    if (-not (Test-Path -LiteralPath $dlib)) { throw "SIGN_DLIB file not found: $dlib" }
    foreach ($file in $files) {
        & $signtool sign /v /fd SHA256 /tr "http://timestamp.acs.microsoft.com" /td SHA256 /dlib $dlib /dmdf $metadata $file
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $file" }
    }
} elseif ($thumbprint) {
    foreach ($file in $files) {
        & $signtool sign /fd SHA256 /tr "http://timestamp.digicert.com" /td SHA256 /sha1 $thumbprint $file
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $file" }
    }
} else {
    throw @"
No signing certificate is configured.
Set SIGN_THUMBPRINT to a code-signing cert in the Windows certificate store,
or set SIGN_METADATA and SIGN_DLIB for Azure Trusted Signing.
"@
}

foreach ($file in $files) {
    & $signtool verify /pa /v $file
    if ($LASTEXITCODE -ne 0) { throw "Signature check failed for $file" }
}

Write-Host "Signed bash-setup.exe and BASH.exe."
