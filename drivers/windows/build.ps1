<#
.SYNOPSIS
    Builds the MIT-licensed VirtMonIddCx Windows Indirect Display Driver (UMDF 2 / IddCx).

.DESCRIPTION
    Compiles VirtMonIddCx.dll directly using MSVC (cl.exe / link.exe) and WDK headers/libs,
    copies VirtMonIddCx.inf, and generates VirtMonIddCx.cat via Inf2Cat.exe.
    Works with standalone Visual Studio 2022 Build Tools (no full Visual Studio IDE needed).

.EXAMPLE
    .\drivers\windows\build.ps1 -Platform x64 -Configuration Release
    .\drivers\windows\build.ps1 -Platform x64 -Configuration Release -TestSign
#>
param(
    [ValidateSet("x64", "ARM64")]
    [string]$Platform = "x64",

    [ValidateSet("Debug", "Release")]
    [string]$Configuration = "Release",

    [string]$SdkVersion = "10.0.22621.0",

    [string]$UmdfVersion = "2.25",

    [string]$IddCxVersion = "1.4",

    [switch]$TestSign
)

$ErrorActionPreference = "Stop"

$kitsRoot = "${env:ProgramFiles(x86)}\Windows Kits\10"
if (-not (Test-Path "$kitsRoot\Include\$SdkVersion\um\iddcx\$IddCxVersion\iddcx.h")) {
    throw "WDK IddCx $IddCxVersion header not found for SDK $SdkVersion. Install WDK: winget install --id=Microsoft.WindowsWDK.$SdkVersion -e"
}

$msvcRoot = Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC" -Directory -ErrorAction SilentlyContinue |
    Sort-Object Name -Descending | Select-Object -First 1
if (-not $msvcRoot) {
    $msvcRoot = Get-ChildItem "${env:ProgramFiles}\Microsoft Visual Studio\2022\*\VC\Tools\MSVC" -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending | Select-Object -First 1
}
if (-not $msvcRoot) {
    throw "MSVC toolset not found. Install Visual Studio 2022 Build Tools with C++ workload."
}

$arch = if ($Platform -eq "ARM64") { "arm64" } else { "x64" }
$cl = Join-Path $msvcRoot.FullName "bin\Hostx64\$arch\cl.exe"
$link = Join-Path $msvcRoot.FullName "bin\Hostx64\$arch\link.exe"
$inf2cat = "$kitsRoot\bin\$SdkVersion\x86\Inf2Cat.exe"

$srcDir = Join-Path $PSScriptRoot "VirtMonIddCx"
$objDir = Join-Path $PSScriptRoot "VirtMonIddCx\build\$Platform\$Configuration"
$distDir = Join-Path $PSScriptRoot "..\..\dist\windows-driver\$Platform"
New-Item -ItemType Directory -Force -Path $objDir, $distDir | Out-Null

$includes = @(
    "/I$($msvcRoot.FullName)\include",
    "/I$kitsRoot\Include\$SdkVersion\ucrt",
    "/I$kitsRoot\Include\$SdkVersion\um",
    "/I$kitsRoot\Include\$SdkVersion\shared",
    "/I$kitsRoot\Include\$SdkVersion\winrt",
    "/I$kitsRoot\Include\$SdkVersion\km\crt",
    "/I$kitsRoot\Include\wdf\umdf\$UmdfVersion",
    "/I$kitsRoot\Include\$SdkVersion\um\iddcx\$IddCxVersion",
    "/I$srcDir\src"
)

$libPaths = @(
    "/LIBPATH:$($msvcRoot.FullName)\lib\$arch",
    "/LIBPATH:$kitsRoot\Lib\$SdkVersion\ucrt\$arch",
    "/LIBPATH:$kitsRoot\Lib\$SdkVersion\um\$arch",
    "/LIBPATH:$kitsRoot\Lib\wdf\umdf\$arch\$UmdfVersion",
    "/LIBPATH:$kitsRoot\Lib\$SdkVersion\um\$arch\iddcx\$IddCxVersion"
)

$optFlags = if ($Configuration -eq "Release") { @("/O2", "/MD") } else { @("/Od", "/Zi", "/MDd") }
$defines = @(
    "/D_UNICODE",
    "/DUNICODE",
    "/D_AMD64_",
    "/DWINVER=0x0A00",
    "/D_WIN32_WINNT=0x0A00",
    "/DNTDDI_VERSION=0x0A000008",
    "/DUMDF_USING_NTSTATUS",
    "/DUMDF_VERSION_MAJOR=$($UmdfVersion.Split('.')[0])",
    "/DUMDF_VERSION_MINOR=$($UmdfVersion.Split('.')[1])",
    "/DIDDCX_VERSION_MAJOR=$($IddCxVersion.Split('.')[0])",
    "/DIDDCX_VERSION_MINOR=$($IddCxVersion.Split('.')[1])",
    "/D_WINDLL",
    "/D_USRDLL"
)

$objPath = Join-Path $objDir "Driver.obj"
$dllPath = Join-Path $distDir "VirtMonIddCx.dll"

Write-Host "Compiling VirtMonIddCx.dll ($Configuration|$Platform)..."
& $cl /nologo /c /std:c++17 /EHsc /W4 /Zc:wchar_t /Zc:inline @optFlags @defines @includes "/Fo$objPath" "$srcDir\src\Driver.cpp"
if ($LASTEXITCODE -ne 0) {
    throw "Compilation failed (exit $LASTEXITCODE)."
}

Write-Host "Linking VirtMonIddCx.dll..."
$libs = @(
    "WdfDriverStubUm.lib",
    "iddcxstub.lib",
    "d3d11.lib",
    "dxgi.lib",
    "dxguid.lib",
    "avrt.lib",
    "kernel32.lib",
    "user32.lib",
    "ole32.lib",
    "uuid.lib",
    "ntdll.lib"
)
& $link /nologo /DLL /NXCOMPAT /DYNAMICBASE /SUBSYSTEM:WINDOWS "/OUT:$dllPath" "/IMPLIB:$objDir\VirtMonIddCx.lib" @libPaths $objPath @libs 2>&1 | Out-Host
if ($LASTEXITCODE -ne 0) {
    throw "Linking failed (exit $LASTEXITCODE)."
}

Remove-Item "$distDir\VirtMonIddCx.exp", "$distDir\VirtMonIddCx.lib" -ErrorAction SilentlyContinue
Copy-Item "$srcDir\VirtMonIddCx.inf" "$distDir\VirtMonIddCx.inf" -Force

if (Test-Path $inf2cat) {
    $osTag = if ($Platform -eq "ARM64") { "10_VB_ARM64" } else { "10_VB_X64" }
    Write-Host "Generating catalog file via Inf2Cat ($osTag)..."
    & $inf2cat "/driver:$distDir" "/os:$osTag"
    if ($LASTEXITCODE -ne 0) {
        Write-Warning "Inf2Cat exited with code $LASTEXITCODE (check INF date/version if needed)."
    }
}

Write-Host "Driver package staged at: $distDir"
Get-ChildItem $distDir | Select-Object Name, Length

if ($TestSign) {
    Write-Host "Creating self-signed test certificate..."
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=VirtMon Test Driver" -CertStoreLocation "Cert:\CurrentUser\My"
    $signtool = Get-ChildItem "$kitsRoot\bin" -Recurse -Filter "signtool.exe" | Where-Object { $_.FullName -like "*x64*" } | Select-Object -First 1
    if ($signtool) {
        foreach ($f in Get-ChildItem $distDir -Include "*.cat", "*.dll" -Recurse) {
            & $signtool.FullName sign /v /fd SHA256 /sha1 $cert.Thumbprint $f.FullName
        }
    }
    Write-Host "Test-signed. Enable test signing with: bcdedit /set testsigning on"
}
