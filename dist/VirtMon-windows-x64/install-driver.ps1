<#
.SYNOPSIS
    Installs or uninstalls the MIT-licensed VirtMonIddCx Windows virtual display driver.

.DESCRIPTION
    Uses native Win32 SetupAPI / NewDev calls (100% MIT, no devcon.exe redistribution needed)
    to create the Root\VirtMonIddCx display adapter and install VirtMonIddCx.inf.
    Automatically prompts for Administrator elevation (UAC) if not already elevated.

.EXAMPLE
    # Install (auto-detects whether the driver uses a self-signed test cert)
    .\installer\windows\install-driver.ps1

    # Install with an explicit driver directory and silently trust a self-signed test cert
    .\installer\windows\install-driver.ps1 -DriverDir "C:\Program Files\VirtMon\driver" -TrustTestCert

    # Remove the virtual display adapter and driver package from the Driver Store
    .\installer\windows\install-driver.ps1 -Uninstall
#>
param(
    [string]$DriverDir = "",
    [switch]$TrustTestCert,
    [switch]$Uninstall,
    [switch]$NoElevate,
    [switch]$Quiet
)

$ErrorActionPreference = "Stop"
$HardwareId = "Root\VirtMonIddCx"
$ConfigPath = "C:\ProgramData\VirtMon\iddcx_config.json"

function Write-Info([string]$msg) {
    if (-not $Quiet) { Write-Host "[VirtMon] $msg" }
}

# Self-elevate via UAC if running non-elevated.
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).
    IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $isAdmin) {
    if ($NoElevate) {
        throw "Administrator privileges are required. Re-run in an elevated PowerShell."
    }
    $argsList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
    if ($DriverDir)     { $argsList += @("-DriverDir", "`"$DriverDir`"") }
    if ($TrustTestCert) { $argsList += "-TrustTestCert" }
    if ($Uninstall)     { $argsList += "-Uninstall" }
    if ($Quiet)         { $argsList += "-Quiet" }
    Write-Info "Requesting Administrator approval (UAC)..."
    $proc = Start-Process -FilePath "powershell.exe" -ArgumentList $argsList -Verb RunAs -Wait -PassThru
    exit $proc.ExitCode
}

# Native Win32 SetupAPI / NewDev helper (same mechanism used by devcon install).
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class VirtMonDriverInstaller
{
    const uint DICD_GENERATE_ID = 0x00000001;
    const uint SPDRP_HARDWAREID = 0x00000001;
    const uint DIF_REGISTERDEVICE = 0x00000019;
    const uint INSTALLFLAG_FORCE = 0x00000001;
    static readonly IntPtr INVALID_HANDLE_VALUE = new IntPtr(-1);

    [StructLayout(LayoutKind.Sequential)]
    public struct SP_DEVINFO_DATA
    {
        public uint cbSize;
        public Guid ClassGuid;
        public uint DevInst;
        public IntPtr Reserved;
    }

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool SetupDiGetINFClassW(
        string infName, out Guid classGuid, StringBuilder className, uint classNameSize, out uint requiredSize);

    [DllImport("setupapi.dll", SetLastError = true)]
    static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid classGuid, IntPtr hwndParent);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool SetupDiCreateDeviceInfoW(
        IntPtr deviceInfoSet, string deviceName, ref Guid classGuid,
        string deviceDescription, IntPtr hwndParent, uint creationFlags, ref SP_DEVINFO_DATA deviceInfoData);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool SetupDiSetDeviceRegistryPropertyW(
        IntPtr deviceInfoSet, ref SP_DEVINFO_DATA deviceInfoData,
        uint property, byte[] propertyBuffer, uint propertyBufferSize);

    [DllImport("setupapi.dll", SetLastError = true)]
    static extern bool SetupDiCallClassInstaller(
        uint installFunction, IntPtr deviceInfoSet, ref SP_DEVINFO_DATA deviceInfoData);

    [DllImport("setupapi.dll", SetLastError = true)]
    static extern bool SetupDiDestroyDeviceInfoList(IntPtr deviceInfoSet);

    [DllImport("newdev.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool UpdateDriverForPlugAndPlayDevicesW(
        IntPtr hwndParent, string hardwareId, string fullInfPath, uint installFlags, out bool rebootRequired);

    public static bool InstallRootDeviceAndDriver(string infPath, string hardwareId, string friendlyName)
    {
        Guid classGuid;
        StringBuilder className = new StringBuilder(64);
        uint reqSize;
        if (!SetupDiGetINFClassW(infPath, out classGuid, className, (uint)className.Capacity, out reqSize))
            throw new InvalidOperationException("SetupDiGetINFClassW failed: " + Marshal.GetLastWin32Error());

        IntPtr devInfoSet = SetupDiCreateDeviceInfoList(ref classGuid, IntPtr.Zero);
        if (devInfoSet == INVALID_HANDLE_VALUE)
            throw new InvalidOperationException("SetupDiCreateDeviceInfoList failed: " + Marshal.GetLastWin32Error());

        try
        {
            SP_DEVINFO_DATA devInfo = new SP_DEVINFO_DATA();
            devInfo.cbSize = (uint)Marshal.SizeOf(typeof(SP_DEVINFO_DATA));

            if (!SetupDiCreateDeviceInfoW(devInfoSet, className.ToString(), ref classGuid,
                friendlyName, IntPtr.Zero, DICD_GENERATE_ID, ref devInfo))
                throw new InvalidOperationException("SetupDiCreateDeviceInfoW failed: " + Marshal.GetLastWin32Error());

            byte[] hwIdBytes = Encoding.Unicode.GetBytes(hardwareId + "\0\0");
            if (!SetupDiSetDeviceRegistryPropertyW(devInfoSet, ref devInfo, SPDRP_HARDWAREID, hwIdBytes, (uint)hwIdBytes.Length))
                throw new InvalidOperationException("SetupDiSetDeviceRegistryPropertyW failed: " + Marshal.GetLastWin32Error());

            if (!SetupDiCallClassInstaller(DIF_REGISTERDEVICE, devInfoSet, ref devInfo))
                throw new InvalidOperationException("SetupDiCallClassInstaller(DIF_REGISTERDEVICE) failed: " + Marshal.GetLastWin32Error());
        }
        finally
        {
            SetupDiDestroyDeviceInfoList(devInfoSet);
        }

        bool rebootRequired;
        if (!UpdateDriverForPlugAndPlayDevicesW(IntPtr.Zero, hardwareId, infPath, INSTALLFLAG_FORCE, out rebootRequired))
            throw new InvalidOperationException("UpdateDriverForPlugAndPlayDevicesW failed: " + Marshal.GetLastWin32Error());

        return rebootRequired;
    }
}
"@

if ($Uninstall) {
    Write-Info "Removing existing $HardwareId device(s)..."
    $devices = Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object { $_.HardwareID -contains $HardwareId -or $_.FriendlyName -like "*VirtMon Virtual Display*" }
    foreach ($d in $devices) {
        Write-Info "Removing device: $($d.InstanceId)"
        & pnputil /remove-device "$($d.InstanceId)" | Out-Null
    }

    Write-Info "Removing VirtMonIddCx packages from Windows Driver Store..."
    $enum = (& pnputil /enum-drivers) -join "`n"
    $blocks = $enum -split "(?=Published Name\s*:)"
    foreach ($b in $blocks) {
        if ($b -match "virtmoniddcx\.inf" -and $b -match "Published Name\s*:\s*(oem\d+\.inf)") {
            $oem = $Matches[1]
            Write-Info "Deleting driver package: $oem"
            & pnputil /delete-driver $oem /uninstall /force | Out-Null
        }
    }
    Write-Info "Uninstall complete."
    exit 0
}

# Resolve driver directory (explicit arg, sibling ./driver, or repo dist/windows-driver/x64).
if (-not $DriverDir) {
    $candidates = @(
        (Join-Path $PSScriptRoot "driver"),
        (Join-Path $PSScriptRoot "..\..\dist\windows-driver\x64"),
        (Join-Path $PSScriptRoot "..\..\dist\windows-driver\ARM64")
    )
    $DriverDir = $candidates | Where-Object { Test-Path (Join-Path $_ "VirtMonIddCx.inf") } | Select-Object -First 1
}

if (-not $DriverDir -or -not (Test-Path (Join-Path $DriverDir "VirtMonIddCx.inf"))) {
    throw "VirtMonIddCx.inf not found. Run .\drivers\windows\build.ps1 first or pass -DriverDir <path>."
}

$infPath = (Resolve-Path (Join-Path $DriverDir "VirtMonIddCx.inf")).Path
$dllPath = Join-Path $DriverDir "VirtMonIddCx.dll"

# Handle self-signed test certificate cleanly if requested or detected.
$sig = Get-AuthenticodeSignature $dllPath
if ($sig.SignerCertificate -and $sig.Status -ne "Valid") {
    $subject = $sig.SignerCertificate.Subject
    if ($TrustTestCert -or $subject -like "*VirtMon Test Driver*") {
        Write-Info "Importing driver signing certificate ($subject) into LocalMachine Root & TrustedPublisher..."
        $cerTmp = Join-Path $env:TEMP "virtmon-driver-cert.cer"
        Export-Certificate -Cert $sig.SignerCertificate -FilePath $cerTmp -Force | Out-Null
        Import-Certificate -FilePath $cerTmp -CertStoreLocation "Cert:\LocalMachine\Root" | Out-Null
        Import-Certificate -FilePath $cerTmp -CertStoreLocation "Cert:\LocalMachine\TrustedPublisher" | Out-Null
        Remove-Item $cerTmp -ErrorAction SilentlyContinue
    }
    # Check Test Signing status via bcdedit.
    $bcd = (& bcdedit /enum "{current}" 2>&1) -join "`n"
    if ($bcd -notmatch "testsigning\s+Yes") {
        Write-Warning "VirtMonIddCx.dll uses a test signature, and Windows Test Signing Mode is OFF."
        Write-Warning "Enable with (Admin + Secure Boot disabled): bcdedit /set testsigning on  (then reboot)."
        Write-Warning "Public GitHub MIT releases signed via SignPath Foundation do NOT need Test Signing Mode."
    }
}

# Seed default driver config if missing.
if (-not (Test-Path $ConfigPath)) {
    $cfgDir = Split-Path $ConfigPath -Parent
    New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
    $defaultJson = @'
{
  "monitor_count": 1,
  "modes": [
    { "width": 2560, "height": 1440, "refresh_hz": 60 },
    { "width": 1920, "height": 1080, "refresh_hz": 60 },
    { "width": 3840, "height": 2160, "refresh_hz": 60 },
    { "width": 1280, "height": 720,  "refresh_hz": 60 }
  ]
}
'@
    Set-Content -Path $ConfigPath -Value $defaultJson -Encoding UTF8
    Write-Info "Created default driver config: $ConfigPath"
}

# Check if device already exists; update in place or create root node.
$existing = Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object { $_.HardwareID -contains $HardwareId } | Select-Object -First 1
if ($existing) {
    Write-Info "Updating existing $HardwareId device ($($existing.InstanceId))..."
    & pnputil /add-driver "$infPath" /install | Out-Host
    & pnputil /restart-device "$($existing.InstanceId)" | Out-Host
} else {
    Write-Info "Creating $HardwareId adapter and installing $infPath..."
    $reboot = [VirtMonDriverInstaller]::InstallRootDeviceAndDriver(
        $infPath,
        $HardwareId,
        "VirtMon Virtual Display Adapter"
    )
    if ($reboot) {
        Write-Info "Driver installed. A system reboot may be required to finish initialization."
    } else {
        Write-Info "VirtMon Virtual Display Adapter installed successfully!"
    }
}
