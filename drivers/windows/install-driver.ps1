<#
.SYNOPSIS
    Installs VirtMonIddCx into the Windows Driver Store and registers Root\VirtMonIddCx.
    Must be run from an Administrator PowerShell after enabling Test Signing Mode (for
    self-signed local builds) or using a SignPath-signed release package.
#>
param(
    [string]$DriverDir = (Join-Path $PSScriptRoot "..\..\dist\windows-driver\x64"),
    [switch]$TrustTestCert
)

$ErrorActionPreference = "Stop"

$inf = Join-Path $DriverDir "VirtMonIddCx.inf"
$dll = Join-Path $DriverDir "VirtMonIddCx.dll"
if (-not (Test-Path $inf) -or -not (Test-Path $dll)) {
    throw "Driver package not found in $DriverDir. Run .\drivers\windows\build.ps1 first."
}

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    throw "Please run this script from an Administrator PowerShell."
}

if ($TrustTestCert) {
    $cert = (Get-AuthenticodeSignature $dll).SignerCertificate
    if ($cert) {
        $cerPath = Join-Path $env:TEMP "virtmon-test.cer"
        Export-Certificate -Cert $cert -FilePath $cerPath | Out-Null
        Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\Root" | Out-Null
        Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\TrustedPublisher" | Out-Null
        Write-Host "Trusted certificate: $($cert.Subject) ($($cert.Thumbprint))"
    }
}

Write-Host "Ensuring initial C:\ProgramData\VirtMon\iddcx_config.json exists..."
New-Item -ItemType Directory -Force -Path "C:\ProgramData\VirtMon" | Out-Null
if (-not (Test-Path "C:\ProgramData\VirtMon\iddcx_config.json")) {
    @"
{
  "monitor_count": 1,
  "modes": [
    { "width": 2560, "height": 1440, "refresh_hz": 60 },
    { "width": 1920, "height": 1080, "refresh_hz": 60 }
  ]
}
"@ | Set-Content -Path "C:\ProgramData\VirtMon\iddcx_config.json" -Encoding UTF8
}

Write-Host "Adding driver to Windows Driver Store..."
pnputil /add-driver $inf /install

$devcon = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\Tools" -Recurse -Filter "devcon.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -like "*x64*" } | Select-Object -First 1

if ($devcon) {
    Write-Host "Creating Root\VirtMonIddCx software adapter via $($devcon.FullName)..."
    & $devcon.FullName install $inf "Root\VirtMonIddCx"
} else {
    Write-Host ""
    Write-Host "Driver added to Driver Store. To attach the virtual adapter:"
    Write-Host "  Device Manager -> Action -> Add legacy hardware -> Display adapters -> Have Disk -> $inf"
}
