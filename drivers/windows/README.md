# Windows Virtual Display Driver (`VirtMonIddCx` — MIT License)

This directory contains VirtMon's own open-source **Windows Indirect Display Driver (UMDF 2 / IddCx)** project under the **MIT License**.

```text
drivers/windows/
├── build.ps1                          # MSBuild + WDK build & optional test-sign script
├── README.md
└── VirtMonIddCx/
    ├── VirtMonIddCx.inf               # Hardware ID: Root\VirtMonIddCx
    ├── VirtMonIddCx.vcxproj           # Visual Studio 2022 + WDK project (x64 / ARM64)
    └── src/
        ├── Driver.h
        └── Driver.cpp                 # IddCx callbacks, EDID generator, D3D11 swapchain loop, JSON config loader
```

## How It Connects to VirtMon (Rust)

- `virtmon` / `virtmon-gui` writes your active monitor count and BetterDummy-style resolution list to:
  ```text
  C:\ProgramData\VirtMon\iddcx_config.json
  ```
  *(Override via `VIRTMON_IDDCX_CONFIG`.)*
- `VirtMonIddCx` reads that JSON on adapter start and mode queries, generates valid EDID v1.3 blocks (`VTM` manufacturer ID), registers up to 16 virtual monitors via `IddCxMonitorArrival`, and drives each swapchain with Direct3D 11.
- On Windows builds where `dist\windows-driver\x64\` exists, `build.rs` embeds the ~62 KB driver package directly into `virtmon.exe` and `virtmon-gui.exe`. Opening `virtmon-gui.exe` (or running `virtmon.exe install-driver`) extracts it to `C:\ProgramData\VirtMon\driver\`, adds it to the Driver Store, and registers `Root\VirtMonIddCx` automatically via one UAC prompt.

---

## Building `VirtMonIddCx` Locally

### 1. Install Prerequisites
- Visual Studio 2022 Build Tools (Desktop development with C++ + Windows 11 SDK)
- **Windows Driver Kit (WDK):**
  ```powershell
  winget install --id=Microsoft.WindowsWDK.10.0.22621 -e
  ```

### 2. Compile (and optionally test-sign)
```powershell
# Release build (x64 or ARM64)
.\drivers\windows\build.ps1 -Platform x64 -Configuration Release

# Release build + local self-signed test certificate
.\drivers\windows\build.ps1 -Platform x64 -Configuration Release -TestSign
```
Output driver package (`.dll`, `.inf`, `.cat`) is staged in `dist\windows-driver\x64\`.

### 3. Installing a Test-Signed Build Locally (Dev Only)
In **Administrator PowerShell**:
```powershell
# 1. Trust the self-signed test certificate
$cert = (Get-AuthenticodeSignature "dist\windows-driver\x64\VirtMonIddCx.dll").SignerCertificate
Export-Certificate -Cert $cert -FilePath "$env:TEMP\virtmon-test.cer" | Out-Null
Import-Certificate -FilePath "$env:TEMP\virtmon-test.cer" -CertStoreLocation "Cert:\LocalMachine\Root" | Out-Null
Import-Certificate -FilePath "$env:TEMP\virtmon-test.cer" -CertStoreLocation "Cert:\LocalMachine\TrustedPublisher" | Out-Null

# 2. Enable Test Signing Mode (requires Secure Boot off, then reboot)
bcdedit /set testsigning on
```
After rebooting, launch `virtmon-gui.exe` (it auto-installs the embedded driver on startup) or run:
```powershell
.\target\release\virtmon.exe install-driver
```

---

## Free Trusted Signing for Your GitHub MIT Release (SignPath Foundation)

Because this repository is open source under the **MIT License**, you do **not** need to pay for an EV certificate to ship signed Windows binaries:

1. Push this repository publicly to GitHub with the root `LICENSE` (MIT).
2. Apply to **[SignPath Foundation](https://signpath.org/)** for free open-source code signing.
3. Connect GitHub Actions to SignPath so every release builds and signs `VirtMonIddCx.dll`, `VirtMonIddCx.cat`, `virtmon.exe`, and `virtmon-gui.exe` automatically.
4. End users can then open `virtmon-gui.exe` with **Secure Boot enabled** and **no Test Signing Mode** required — the embedded driver installs automatically with a single UAC prompt.
