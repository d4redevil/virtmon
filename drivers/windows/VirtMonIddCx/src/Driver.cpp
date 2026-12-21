// MIT License - Copyright (c) 2026 VirtMon Contributors
//
// VirtMonIddCx — Windows Indirect Display Driver (UMDF 2 / IddCx).

#include "Driver.h"

#include <algorithm>
#include <avrt.h>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <sstream>
#include <string>

#pragma comment(lib, "avrt.lib")

namespace VirtMon::IddCx
{
    namespace
    {
        bool ParseUintAfterKey(const std::string& text, size_t startPos, const char* key, UINT& outVal)
        {
            const auto pos = text.find(key, startPos);
            if (pos == std::string::npos)
                return false;
            auto p = text.find(':', pos);
            if (p == std::string::npos)
                return false;
            ++p;
            while (p < text.size() && (std::isspace(static_cast<unsigned char>(text[p])) || text[p] == '"'))
                ++p;
            if (p >= text.size() || !std::isdigit(static_cast<unsigned char>(text[p])))
                return false;
            unsigned long val = 0;
            while (p < text.size() && std::isdigit(static_cast<unsigned char>(text[p])))
            {
                val = val * 10 + (text[p] - '0');
                ++p;
            }
            outVal = static_cast<UINT>(val);
            return true;
        }

        void EnsureDefaultModes(DriverConfig& cfg)
        {
            if (!cfg.modes.empty())
                return;
            cfg.modes = {
                { 1920, 1080, 60 },
                { 2560, 1440, 60 },
                { 3840, 2160, 60 },
                { 1280, 720,  60 },
            };
        }
    }

    DriverConfig LoadDriverConfig()
    {
        DriverConfig cfg;
        cfg.monitorCount = 1;

        std::ifstream file(kConfigPath);
        if (!file.is_open())
        {
            EnsureDefaultModes(cfg);
            return cfg;
        }

        std::stringstream buffer;
        buffer << file.rdbuf();
        const std::string text = buffer.str();

        UINT parsedCount = 1;
        if (ParseUintAfterKey(text, 0, "\"monitor_count\"", parsedCount))
        {
            cfg.monitorCount = std::clamp(parsedCount, 0u, kMaxVirtualMonitors);
        }

        size_t cursor = text.find("\"modes\"");
        while (cursor != std::string::npos)
        {
            const size_t objStart = text.find('{', cursor);
            if (objStart == std::string::npos)
                break;
            const size_t objEnd = text.find('}', objStart);
            if (objEnd == std::string::npos)
                break;

            const std::string slice = text.substr(objStart, objEnd - objStart + 1);
            DisplayModeEntry mode{};
            if (ParseUintAfterKey(slice, 0, "\"width\"", mode.width) &&
                ParseUintAfterKey(slice, 0, "\"height\"", mode.height))
            {
                UINT hz = 60;
                if (ParseUintAfterKey(slice, 0, "\"refresh_hz\"", hz))
                    mode.refreshHz = std::clamp(hz, 1u, 500u);

                if (mode.width >= 320 && mode.height >= 200 &&
                    mode.width <= 15360 && mode.height <= 8640)
                {
                    cfg.modes.push_back(mode);
                }
            }
            cursor = objEnd + 1;
        }

        EnsureDefaultModes(cfg);
        return cfg;
    }

    std::array<BYTE, 128> BuildVirtualEdid(UINT monitorIndex, UINT preferredW, UINT preferredH, UINT preferredHz)
    {
        std::array<BYTE, 128> edid{};

        // EDID 1.3 fixed header
        const BYTE header[8] = { 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00 };
        std::copy(std::begin(header), std::end(header), edid.begin());

        // Manufacturer ID "VTM" (5-bit compressed ASCII: V=22, T=20, M=13)
        const uint16_t mfg = static_cast<uint16_t>((22 << 10) | (20 << 5) | 13);
        edid[8] = static_cast<BYTE>((mfg >> 8) & 0xFF);
        edid[9] = static_cast<BYTE>(mfg & 0xFF);

        // Product code (little-endian)
        edid[10] = 0x01;
        edid[11] = 0x00;

        // Serial number (little-endian)
        const uint32_t serial = 0x00010000u + monitorIndex;
        edid[12] = static_cast<BYTE>(serial & 0xFF);
        edid[13] = static_cast<BYTE>((serial >> 8) & 0xFF);
        edid[14] = static_cast<BYTE>((serial >> 16) & 0xFF);
        edid[15] = static_cast<BYTE>((serial >> 24) & 0xFF);

        // Manufacture week / year (2026 -> 2026 - 1990 = 36)
        edid[16] = 1;
        edid[17] = 36;

        // EDID version 1.3
        edid[18] = 1;
        edid[19] = 3;

        // Digital input (8-bit color depth, DisplayPort-like), physical size ~60x34cm (27")
        edid[20] = 0xA0;
        edid[21] = 60;
        edid[22] = 34;
        edid[23] = 120; // Gamma 2.2 ((120 + 100) / 100)
        edid[24] = 0x0A; // RGB + preferred timing mode in DTD 1

        // Detailed Timing Descriptor 1 (offset 54) from preferred mode
        const UINT hBlank = 160;
        const UINT vBlank = 45;
        const UINT hTotal = preferredW + hBlank;
        const UINT vTotal = preferredH + vBlank;
        const uint32_t pixelClock10kHz = static_cast<uint32_t>(
            (static_cast<uint64_t>(hTotal) * vTotal * preferredHz) / 10000ULL);

        edid[54] = static_cast<BYTE>(pixelClock10kHz & 0xFF);
        edid[55] = static_cast<BYTE>((pixelClock10kHz >> 8) & 0xFF);
        edid[56] = static_cast<BYTE>(preferredW & 0xFF);
        edid[57] = static_cast<BYTE>(hBlank & 0xFF);
        edid[58] = static_cast<BYTE>((((preferredW >> 8) & 0x0F) << 4) | ((hBlank >> 8) & 0x0F));
        edid[59] = static_cast<BYTE>(preferredH & 0xFF);
        edid[60] = static_cast<BYTE>(vBlank & 0xFF);
        edid[61] = static_cast<BYTE>((((preferredH >> 8) & 0x0F) << 4) | ((vBlank >> 8) & 0x0F));
        edid[62] = 48; // H sync offset
        edid[63] = 32; // H sync pulse width
        edid[64] = static_cast<BYTE>((3 << 4) | 5); // V sync offset=3, pulse=5
        edid[66] = 0x58; // H image size mm LSB (~600mm)
        edid[67] = 0x54; // V image size mm LSB (~340mm)
        edid[68] = 0x21; // image size MSBs
        edid[71] = 0x1E; // Non-interlaced digital separate sync

        // Monitor Name Descriptor (offset 72, tag 0xFC)
        edid[75] = 0xFC;
        char label[14]{};
        std::snprintf(label, sizeof(label), "VirtMon %u", monitorIndex + 1);
        size_t len = std::min<size_t>(std::strlen(label), 12);
        for (size_t i = 0; i < len; ++i)
            edid[77 + i] = static_cast<BYTE>(label[i]);
        if (len < 13)
            edid[77 + len] = 0x0A;
        for (size_t i = len + 1; i < 13; ++i)
            edid[77 + i] = 0x20;

        // EDID checksum byte (sum of all 128 bytes mod 256 == 0)
        BYTE sum = 0;
        for (size_t i = 0; i < 127; ++i)
            sum = static_cast<BYTE>(sum + edid[i]);
        edid[127] = static_cast<BYTE>(0x100 - sum);
        return edid;
    }

    IDDCX_TARGET_MODE MakeTargetMode(UINT width, UINT height, UINT refreshHz)
    {
        IDDCX_TARGET_MODE mode{};
        mode.Size = sizeof(mode);

        const UINT hTotal = width + 160;
        const UINT vTotal = height + 45;
        const UINT64 pixelRate = static_cast<UINT64>(hTotal) * static_cast<UINT64>(vTotal) * refreshHz;

        auto& sig = mode.TargetVideoSignalInfo.targetVideoSignalInfo;
        sig.pixelRate = pixelRate;
        sig.hSyncFreq.Numerator = static_cast<UINT>(pixelRate);
        sig.hSyncFreq.Denominator = hTotal;
        sig.vSyncFreq.Numerator = refreshHz;
        sig.vSyncFreq.Denominator = 1;
        sig.activeSize.cx = width;
        sig.activeSize.cy = height;
        sig.totalSize.cx = hTotal;
        sig.totalSize.cy = vTotal;
        sig.AdditionalSignalInfo.vSyncFreqDivider = 0;
        sig.AdditionalSignalInfo.videoStandard = 255; // Other
        sig.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE;
        return mode;
    }

    // ==================== Direct3DDevice ====================

    Direct3DDevice::Direct3DDevice(LUID adapterLuid) : m_adapterLuid(adapterLuid) {}

    HRESULT Direct3DDevice::Init()
    {
        HRESULT hr = CreateDXGIFactory2(0, IID_PPV_ARGS(&m_dxgiFactory));
        if (FAILED(hr))
            return hr;

        hr = m_dxgiFactory->EnumAdapterByLuid(m_adapterLuid, IID_PPV_ARGS(&m_adapter));
        if (FAILED(hr))
            return hr;

        hr = D3D11CreateDevice(
            m_adapter.Get(),
            D3D_DRIVER_TYPE_UNKNOWN,
            nullptr,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            nullptr,
            0,
            D3D11_SDK_VERSION,
            &m_device,
            nullptr,
            &m_deviceContext);
        if (FAILED(hr))
            return hr;

        return m_device.As(&m_dxgiDevice);
    }

    // ==================== SwapChainProcessor ====================

    SwapChainProcessor::SwapChainProcessor(
        IDDCX_SWAPCHAIN swapChain,
        std::shared_ptr<Direct3DDevice> device,
        HANDLE availableEvent)
        : m_swapChain(swapChain)
        , m_device(std::move(device))
        , m_availableEvent(availableEvent)
    {
        m_terminateEvent = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        m_thread = std::thread([this]() { Run(); });
    }

    SwapChainProcessor::~SwapChainProcessor()
    {
        if (m_terminateEvent)
            SetEvent(m_terminateEvent);
        if (m_thread.joinable())
            m_thread.join();
        if (m_terminateEvent)
            CloseHandle(m_terminateEvent);
    }

    void SwapChainProcessor::Run()
    {
        DWORD avTask = 0;
        HANDLE avHandle = AvSetMmThreadCharacteristicsW(L"Distribution", &avTask);

        IDARG_IN_SWAPCHAINSETDEVICE setDevice{};
        setDevice.pDevice = m_device->DxgiDevice();
        HRESULT hr = IddCxSwapChainSetDevice(m_swapChain, &setDevice);

        if (SUCCEEDED(hr))
        {
            HANDLE waitHandles[2] = { m_availableEvent, m_terminateEvent };
            for (;;)
            {
                IDARG_OUT_RELEASEANDACQUIREBUFFER buffer{};
                hr = IddCxSwapChainReleaseAndAcquireBuffer(m_swapChain, &buffer);

                if (hr == E_PENDING)
                {
                    const DWORD res = WaitForMultipleObjects(2, waitHandles, FALSE, 100);
                    if (res == WAIT_OBJECT_0 + 1)
                        break;
                    continue;
                }

                if (SUCCEEDED(hr))
                {
                    // Acknowledge frame consumption so DWM keeps rendering smoothly.
                    // Future versions can copy buffer.MetaData.pSurface for streaming/capture.
                    if (buffer.MetaData.pSurface)
                        buffer.MetaData.pSurface->Release();
                    IddCxSwapChainFinishedProcessingFrame(m_swapChain);
                }
                else
                {
                    break;
                }
            }
        }

        if (avHandle)
            AvRevertMmThreadCharacteristics(avHandle);
    }

    // ==================== IndirectDeviceContext ====================

    IndirectDeviceContext::IndirectDeviceContext(WDFDEVICE wdfDevice)
        : m_wdfDevice(wdfDevice)
    {
        m_config = LoadDriverConfig();
    }

    void IndirectDeviceContext::InitAdapter()
    {
        IDDCX_ADAPTER_CAPS caps{};
        caps.Size = sizeof(caps);
        caps.MaxMonitorsSupported = kMaxVirtualMonitors;
        caps.EndPointDiagnostics.Size = sizeof(caps.EndPointDiagnostics);
        caps.EndPointDiagnostics.GammaSupport = IDDCX_FEATURE_IMPLEMENTATION_NONE;
        caps.EndPointDiagnostics.TransmissionType = IDDCX_TRANSMISSION_TYPE_WIRED_OTHER;
        caps.EndPointDiagnostics.pEndPointFriendlyName = L"VirtMon Indirect Display Adapter";
        caps.EndPointDiagnostics.pEndPointManufacturerName = L"VirtMon Open Source";
        caps.EndPointDiagnostics.pEndPointModelName = L"VirtMonIddCx";

        WDF_OBJECT_ATTRIBUTES attr{};
        WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attr, IndirectDeviceContextWrapper);

        IDARG_IN_ADAPTER_INIT initIn{};
        initIn.WdfDevice = m_wdfDevice;
        initIn.pCaps = &caps;
        initIn.ObjectAttributes = &attr;

        IDARG_OUT_ADAPTER_INIT initOut{};
        NTSTATUS status = IddCxAdapterInitAsync(&initIn, &initOut);
        if (NT_SUCCESS(status))
        {
            m_adapter = initOut.AdapterObject;
            auto* wrapper = WdfObjectGet_IndirectDeviceContextWrapper(m_adapter);
            wrapper->context = this;
        }
    }

    void IndirectDeviceContext::FinishInit(UINT /*connectorIndex*/)
    {
        CreateMonitors();
    }

    void IndirectDeviceContext::CreateMonitors()
    {
        const auto& preferred = m_config.modes.front();
        for (UINT i = 0; i < m_config.monitorCount; ++i)
        {
            auto edid = BuildVirtualEdid(i, preferred.width, preferred.height, preferred.refreshHz);

            WDF_OBJECT_ATTRIBUTES attr{};
            WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attr, IndirectMonitorContextWrapper);

            IDDCX_MONITOR_INFO info{};
            info.Size = sizeof(info);
            info.MonitorType = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI;
            info.ConnectorIndex = i;
            info.MonitorDescription.Size = sizeof(info.MonitorDescription);
            info.MonitorDescription.Type = IDDCX_MONITOR_DESCRIPTION_TYPE_EDID;
            info.MonitorDescription.DataSize = static_cast<UINT>(edid.size());
            info.MonitorDescription.pData = edid.data();

            IDARG_IN_MONITORCREATE createIn{};
            createIn.ObjectAttributes = &attr;
            createIn.pMonitorInfo = &info;

            IDARG_OUT_MONITORCREATE createOut{};
            if (!NT_SUCCESS(IddCxMonitorCreate(m_adapter, &createIn, &createOut)))
                continue;

            auto* monWrapper = WdfObjectGet_IndirectMonitorContextWrapper(createOut.MonitorObject);
            monWrapper->context = new IndirectMonitorContext(createOut.MonitorObject);

            IDARG_OUT_MONITORARRIVAL arrivalOut{};
            if (NT_SUCCESS(IddCxMonitorArrival(createOut.MonitorObject, &arrivalOut)))
            {
                m_monitors.push_back(createOut.MonitorObject);
            }
        }
    }

    // ==================== IndirectMonitorContext ====================

    IndirectMonitorContext::IndirectMonitorContext(IDDCX_MONITOR monitor)
        : m_monitor(monitor) {}

    void IndirectMonitorContext::AssignSwapChain(
        IDDCX_SWAPCHAIN swapChain, LUID renderAdapter, HANDLE newFrameEvent)
    {
        m_processor.reset();
        auto d3d = std::make_shared<Direct3DDevice>(renderAdapter);
        if (FAILED(d3d->Init()))
        {
            WdfObjectDelete(swapChain);
            return;
        }
        m_processor = std::make_unique<SwapChainProcessor>(swapChain, std::move(d3d), newFrameEvent);
    }

    void IndirectMonitorContext::UnassignSwapChain()
    {
        m_processor.reset();
    }
}

// ==================== WDF / IddCx Entry Points ====================

extern "C" NTSTATUS DriverEntry(PDRIVER_OBJECT driverObject, PUNICODE_STRING registryPath)
{
    WDF_DRIVER_CONFIG config{};
    WDF_DRIVER_CONFIG_INIT(&config, VirtMonEvtDeviceAdd);
    return WdfDriverCreate(driverObject, registryPath, WDF_NO_OBJECT_ATTRIBUTES, &config, WDF_NO_HANDLE);
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtDeviceAdd(WDFDRIVER /*driver*/, PWDFDEVICE_INIT deviceInit)
{
    WDF_PNPPOWER_EVENT_CALLBACKS pnp{};
    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&pnp);
    pnp.EvtDeviceD0Entry = VirtMonEvtD0Entry;
    WdfDeviceInitSetPnpPowerEventCallbacks(deviceInit, &pnp);

    IDD_CX_CLIENT_CONFIG iddConfig{};
    IDD_CX_CLIENT_CONFIG_INIT(&iddConfig);
    iddConfig.EvtIddCxAdapterInitFinished = VirtMonEvtIddCxAdapterInitFinished;
    iddConfig.EvtIddCxAdapterCommitModes = VirtMonEvtIddCxAdapterCommitModes;
    iddConfig.EvtIddCxParseMonitorDescription = VirtMonEvtIddCxParseMonitorDescription;
    iddConfig.EvtIddCxMonitorGetDefaultDescriptionModes = VirtMonEvtIddCxMonitorGetDefaultDescriptionModes;
    iddConfig.EvtIddCxMonitorQueryTargetModes = VirtMonEvtIddCxMonitorQueryTargetModes;
    iddConfig.EvtIddCxMonitorAssignSwapChain = VirtMonEvtIddCxMonitorAssignSwapChain;
    iddConfig.EvtIddCxMonitorUnassignSwapChain = VirtMonEvtIddCxMonitorUnassignSwapChain;

    NTSTATUS status = IddCxDeviceInitConfig(deviceInit, &iddConfig);
    if (!NT_SUCCESS(status))
        return status;

    WDF_OBJECT_ATTRIBUTES attr{};
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attr, IndirectDeviceContextWrapper);
    attr.EvtCleanupCallback = [](WDFOBJECT obj) {
        auto* w = WdfObjectGet_IndirectDeviceContextWrapper(obj);
        if (w)
            w->Cleanup();
    };

    WDFDEVICE device = nullptr;
    status = WdfDeviceCreate(&deviceInit, &attr, &device);
    if (!NT_SUCCESS(status))
        return status;

    status = IddCxDeviceInitialize(device);
    if (!NT_SUCCESS(status))
        return status;

    auto* wrapper = WdfObjectGet_IndirectDeviceContextWrapper(device);
    wrapper->context = new VirtMon::IddCx::IndirectDeviceContext(device);
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtD0Entry(WDFDEVICE device, WDF_POWER_DEVICE_STATE /*previousState*/)
{
    auto* wrapper = WdfObjectGet_IndirectDeviceContextWrapper(device);
    if (wrapper && wrapper->context)
        wrapper->context->InitAdapter();
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxAdapterInitFinished(
    IDDCX_ADAPTER adapter, const IDARG_IN_ADAPTER_INIT_FINISHED* /*inArgs*/)
{
    auto* wrapper = WdfObjectGet_IndirectDeviceContextWrapper(adapter);
    if (wrapper && wrapper->context)
        wrapper->context->FinishInit(0);
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxAdapterCommitModes(
    IDDCX_ADAPTER /*adapter*/, const IDARG_IN_COMMITMODES* /*inArgs*/)
{
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxParseMonitorDescription(
    const IDARG_IN_PARSEMONITORDESCRIPTION* inArgs,
    IDARG_OUT_PARSEMONITORDESCRIPTION* outArgs)
{
    // Load modes dynamically from C:\ProgramData\VirtMon\iddcx_config.json.
    auto cfg = VirtMon::IddCx::LoadDriverConfig();
    outArgs->MonitorModeBufferOutputCount = static_cast<UINT>(cfg.modes.size());
    outArgs->PreferredMonitorModeIdx = 0;

    if (inArgs->MonitorModeBufferInputCount >= cfg.modes.size() && inArgs->pMonitorModes != nullptr)
    {
        for (size_t i = 0; i < cfg.modes.size(); ++i)
        {
            const auto& m = cfg.modes[i];
            auto& dst = inArgs->pMonitorModes[i];
            dst.Size = sizeof(dst);
            dst.Origin = IDDCX_MONITOR_MODE_ORIGIN_MONITORDESCRIPTOR;
            dst.MonitorVideoSignalInfo =
                VirtMon::IddCx::MakeTargetMode(m.width, m.height, m.refreshHz)
                    .TargetVideoSignalInfo.targetVideoSignalInfo;
        }
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxMonitorGetDefaultDescriptionModes(
    IDDCX_MONITOR /*monitor*/,
    const IDARG_IN_GETDEFAULTDESCRIPTIONMODES* inArgs,
    IDARG_OUT_GETDEFAULTDESCRIPTIONMODES* outArgs)
{
    auto cfg = VirtMon::IddCx::LoadDriverConfig();
    outArgs->DefaultMonitorModeBufferOutputCount = static_cast<UINT>(cfg.modes.size());
    outArgs->PreferredMonitorModeIdx = 0;

    if (inArgs->DefaultMonitorModeBufferInputCount >= cfg.modes.size()
        && inArgs->pDefaultMonitorModes != nullptr)
    {
        for (size_t i = 0; i < cfg.modes.size(); ++i)
        {
            const auto& m = cfg.modes[i];
            auto& dst = inArgs->pDefaultMonitorModes[i];
            dst.Size = sizeof(dst);
            dst.Origin = IDDCX_MONITOR_MODE_ORIGIN_DRIVER;
            dst.MonitorVideoSignalInfo = VirtMon::IddCx::MakeTargetMode(m.width, m.height, m.refreshHz).TargetVideoSignalInfo.targetVideoSignalInfo;
        }
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxMonitorQueryTargetModes(
    IDDCX_MONITOR /*monitor*/,
    const IDARG_IN_QUERYTARGETMODES* inArgs,
    IDARG_OUT_QUERYTARGETMODES* outArgs)
{
    auto cfg = VirtMon::IddCx::LoadDriverConfig();
    outArgs->TargetModeBufferOutputCount = static_cast<UINT>(cfg.modes.size());

    if (inArgs->TargetModeBufferInputCount >= cfg.modes.size()
        && inArgs->pTargetModes != nullptr)
    {
        for (size_t i = 0; i < cfg.modes.size(); ++i)
        {
            const auto& m = cfg.modes[i];
            inArgs->pTargetModes[i] = VirtMon::IddCx::MakeTargetMode(m.width, m.height, m.refreshHz);
        }
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxMonitorAssignSwapChain(
    IDDCX_MONITOR monitor, const IDARG_IN_SETSWAPCHAIN* inArgs)
{
    auto* wrapper = WdfObjectGet_IndirectMonitorContextWrapper(monitor);
    if (wrapper && wrapper->context)
    {
        wrapper->context->AssignSwapChain(
            inArgs->hSwapChain, inArgs->RenderAdapterLuid, inArgs->hNextSurfaceAvailable);
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS VirtMonEvtIddCxMonitorUnassignSwapChain(IDDCX_MONITOR monitor)
{
    auto* wrapper = WdfObjectGet_IndirectMonitorContextWrapper(monitor);
    if (wrapper && wrapper->context)
        wrapper->context->UnassignSwapChain();
    return STATUS_SUCCESS;
}
