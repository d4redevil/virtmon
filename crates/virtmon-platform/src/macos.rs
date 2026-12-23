//! macOS virtual display backend using CoreGraphics private `CGVirtualDisplay` APIs.
//!
//! This follows the exact mechanism popularized by **BetterDummy / BetterDisplay**:
//! 1. Look up `CGVirtualDisplayDescriptor`, `CGVirtualDisplayMode`,
//!    `CGVirtualDisplaySettings`, and `CGVirtualDisplay` via the Objective-C runtime
//!    (no private SDK headers required at compile time).
//! 2. Populate `CGVirtualDisplayDescriptor` (`name`, `maxPixelsWide`, `maxPixelsHigh`,
//!    `sizeInMillimeters`, `vendorID`, `productID`, `serialNum`, `queue`).
//! 3. Construct an array of `CGVirtualDisplayMode` objects containing the full
//!    BetterDummy-style resolution list for the monitor's aspect ratio.
//! 4. Configure `CGVirtualDisplaySettings` with `modes` and `hiDPI = 1` (Retina scaling).
//! 5. Instantiate `CGVirtualDisplay` with `-initWithDescriptor:` and call `-applySettings:`.
//! 6. Keep the `CGVirtualDisplay` instance retained for the lifetime of the virtual monitor;
//!    dropping/releasing it immediately tears down the display in macOS WindowServer.
//!
//! Caveats (inherited from macOS private APIs):
//! - Not eligible for the Mac App Store.
//! - Refresh rates are typically clamped to 60 Hz depending on macOS version.
//! - Requires the host process (GUI or daemon) to stay alive while the monitor is active.

use virtmon_core::{
    BackendCapabilities, BackendDiagnostic, BackendKind, DisplayBackend, MonitorId, Result,
    VirtMonError, VirtualMonitorConfig, VirtualMonitorInfo,
};

#[cfg(target_os = "macos")]
use virtmon_core::MonitorStatus;

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::{c_char, c_void, CString};
    use std::mem;
    use std::ptr;

    type Id = *mut c_void;
    type Class = *mut c_void;
    type Sel = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Class;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {}

    extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> Id;
    }

    struct AutoreleasePool(*mut c_void);
    impl AutoreleasePool {
        fn new() -> Self {
            unsafe { Self(objc_autoreleasePoolPush()) }
        }
    }
    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            unsafe { objc_autoreleasePoolPop(self.0) }
        }
    }

    #[inline]
    unsafe fn get_class(name: &str) -> Option<Class> {
        let c = CString::new(name).ok()?;
        let cls = objc_getClass(c.as_ptr());
        if cls.is_null() {
            None
        } else {
            Some(cls)
        }
    }

    #[inline]
    unsafe fn sel(name: &str) -> Sel {
        let c = CString::new(name).expect("valid selector");
        sel_registerName(c.as_ptr())
    }

    #[inline]
    unsafe fn msg0_id(obj: Id, s: Sel) -> Id {
        let f: extern "C" fn(Id, Sel) -> Id = mem::transmute(objc_msgSend as *const ());
        f(obj, s)
    }

    #[inline]
    unsafe fn msg0_void(obj: Id, s: Sel) {
        let f: extern "C" fn(Id, Sel) = mem::transmute(objc_msgSend as *const ());
        f(obj, s)
    }

    #[inline]
    unsafe fn msg0_u32(obj: Id, s: Sel) -> u32 {
        let f: extern "C" fn(Id, Sel) -> u32 = mem::transmute(objc_msgSend as *const ());
        f(obj, s)
    }

    #[inline]
    unsafe fn msg1_id(obj: Id, s: Sel, arg: Id) -> Id {
        let f: extern "C" fn(Id, Sel, Id) -> Id = mem::transmute(objc_msgSend as *const ());
        f(obj, s, arg)
    }

    #[inline]
    unsafe fn msg1_id_bool(obj: Id, s: Sel, arg: Id) -> bool {
        let f: extern "C" fn(Id, Sel, Id) -> i8 = mem::transmute(objc_msgSend as *const ());
        f(obj, s, arg) != 0
    }

    #[inline]
    unsafe fn msg1_id_void(obj: Id, s: Sel, arg: Id) {
        let f: extern "C" fn(Id, Sel, Id) = mem::transmute(objc_msgSend as *const ());
        f(obj, s, arg)
    }

    #[inline]
    unsafe fn msg1_u32_void(obj: Id, s: Sel, arg: u32) {
        let f: extern "C" fn(Id, Sel, u32) = mem::transmute(objc_msgSend as *const ());
        f(obj, s, arg)
    }

    #[inline]
    unsafe fn msg1_size_void(obj: Id, s: Sel, arg: CGSize) {
        let f: extern "C" fn(Id, Sel, CGSize) = mem::transmute(objc_msgSend as *const ());
        f(obj, s, arg)
    }

    #[inline]
    unsafe fn msg1_point_void(obj: Id, s: Sel, arg: CGPoint) {
        let f: extern "C" fn(Id, Sel, CGPoint) = mem::transmute(objc_msgSend as *const ());
        f(obj, s, arg)
    }

    #[inline]
    unsafe fn responds_to(obj: Id, s: Sel) -> bool {
        let f: extern "C" fn(Id, Sel, Sel) -> i8 = mem::transmute(objc_msgSend as *const ());
        f(obj, sel("respondsToSelector:"), s) != 0
    }

    #[inline]
    unsafe fn msg1_cstr_id(cls: Class, s: Sel, arg: *const c_char) -> Id {
        let f: extern "C" fn(Class, Sel, *const c_char) -> Id =
            mem::transmute(objc_msgSend as *const ());
        f(cls, s, arg)
    }

    #[inline]
    unsafe fn msg2_ptr_usize_id(cls: Class, s: Sel, ptr: *const Id, count: usize) -> Id {
        let f: extern "C" fn(Class, Sel, *const Id, usize) -> Id =
            mem::transmute(objc_msgSend as *const ());
        f(cls, s, ptr, count)
    }

    #[inline]
    unsafe fn init_mode(obj: Id, width: u32, height: u32, refresh_rate: f64) -> Id {
        let f: extern "C" fn(Id, Sel, u32, u32, f64) -> Id =
            mem::transmute(objc_msgSend as *const ());
        f(obj, sel("initWithWidth:height:refreshRate:"), width, height, refresh_rate)
    }

    struct RetainedDisplay {
        info: VirtualMonitorInfo,
        handle: Id,
        queue: Id,
    }

    // CGVirtualDisplay is retained with its own serial dispatch queue under &mut self.
    unsafe impl Send for RetainedDisplay {}

    impl Drop for RetainedDisplay {
        fn drop(&mut self) {
            unsafe {
                if !self.handle.is_null() {
                    msg0_void(self.handle, sel("release"));
                    self.handle = ptr::null_mut();
                }
                if !self.queue.is_null() {
                    msg0_void(self.queue, sel("release"));
                    self.queue = ptr::null_mut();
                }
            }
        }
    }

    pub struct MacOsVirtualDisplayBackend {
        displays: Vec<RetainedDisplay>,
        next_serial: u32,
    }

    impl MacOsVirtualDisplayBackend {
        pub fn new() -> Self {
            Self {
                displays: Vec::new(),
                next_serial: 1,
            }
        }

        fn allocate_unique_serial(&mut self, requested: u32) -> u32 {
            let taken = requested == 0
                || self
                    .displays
                    .iter()
                    .any(|d| d.info.config.serial_number == requested);
            if !taken {
                self.next_serial = self.next_serial.max(requested.saturating_add(1));
                return requested;
            }
            while self
                .displays
                .iter()
                .any(|d| d.info.config.serial_number == self.next_serial)
            {
                self.next_serial = self.next_serial.saturating_add(1);
            }
            let assigned = self.next_serial;
            self.next_serial = self.next_serial.saturating_add(1);
            assigned
        }

        fn classes_available() -> bool {
            unsafe {
                get_class("CGVirtualDisplay").is_some()
                    && get_class("CGVirtualDisplayDescriptor").is_some()
                    && get_class("CGVirtualDisplaySettings").is_some()
                    && get_class("CGVirtualDisplayMode").is_some()
            }
        }

        fn build_settings(config: &VirtualMonitorConfig) -> Result<Id> {
            unsafe {
                let mode_cls = get_class("CGVirtualDisplayMode").ok_or_else(|| {
                    VirtMonError::BackendUnavailable {
                        backend: BackendKind::MacOsCgVirtualDisplay.to_string(),
                        reason: "CGVirtualDisplayMode class not found".to_string(),
                    }
                })?;
                let settings_cls = get_class("CGVirtualDisplaySettings").ok_or_else(|| {
                    VirtMonError::BackendUnavailable {
                        backend: BackendKind::MacOsCgVirtualDisplay.to_string(),
                        reason: "CGVirtualDisplaySettings class not found".to_string(),
                    }
                })?;
                let ns_array_cls = get_class("NSArray").ok_or_else(|| {
                    VirtMonError::Platform("NSArray Objective-C class not found".to_string())
                })?;

                let mut mode_objs: Vec<Id> = Vec::new();
                let alloc_sel = sel("alloc");
                let autorelease_sel = sel("autorelease");

                let (max_w, max_h) = config.max_dimensions();

                // Primary active mode
                let primary = init_mode(
                    msg0_id(mode_cls, alloc_sel),
                    config.width.min(max_w),
                    config.height.min(max_h),
                    config.refresh_rate_hz,
                );
                if !primary.is_null() {
                    mode_objs.push(msg0_id(primary, autorelease_sel));
                }

                // Additional BetterDummy-style resolution list modes (clamped to descriptor max)
                for m in &config.modes {
                    if (m.width == config.width && m.height == config.height)
                        || m.width > max_w
                        || m.height > max_h
                    {
                        continue;
                    }
                    let obj = init_mode(
                        msg0_id(mode_cls, alloc_sel),
                        m.width,
                        m.height,
                        m.refresh_rate_hz,
                    );
                    if !obj.is_null() {
                        mode_objs.push(msg0_id(obj, autorelease_sel));
                    }
                }

                let modes_array = msg2_ptr_usize_id(
                    ns_array_cls,
                    sel("arrayWithObjects:count:"),
                    mode_objs.as_ptr(),
                    mode_objs.len(),
                );

                let settings = msg0_id(msg0_id(settings_cls, alloc_sel), sel("init"));
                let hidpi_sel = sel("setHiDPI:");
                if responds_to(settings, hidpi_sel) {
                    msg1_u32_void(settings, hidpi_sel, u32::from(config.hidpi));
                }
                msg1_id_void(settings, sel("setModes:"), modes_array);

                Ok(msg0_id(settings, autorelease_sel))
            }
        }
    }

    impl Default for MacOsVirtualDisplayBackend {
        fn default() -> Self {
            Self::new()
        }
    }

    impl DisplayBackend for MacOsVirtualDisplayBackend {
        fn kind(&self) -> BackendKind {
            BackendKind::MacOsCgVirtualDisplay
        }

        fn capabilities(&self) -> BackendCapabilities {
            BackendCapabilities {
                supports_custom_modes: true,
                supports_hidpi: true,
                supports_positioning: false,
                supports_live_update: true,
                requires_driver_install: false,
                requires_elevated_privileges: false,
                uses_private_api: true,
                notes: "Uses macOS private CGVirtualDisplay API (same mechanism as BetterDummy). \
                        Displays persist while the process stays running (ideal for the GUI/tray app)."
                    .to_string(),
            }
        }

        fn diagnose(&self) -> BackendDiagnostic {
            let available = Self::classes_available();
            BackendDiagnostic {
                backend: BackendKind::MacOsCgVirtualDisplay,
                available,
                summary: if available {
                    "Ready (CoreGraphics CGVirtualDisplay classes detected)".to_string()
                } else {
                    "Unavailable (CGVirtualDisplay private classes not exposed on this macOS version)".to_string()
                },
                details: vec![
                    "No kernel extension or driver installation required on macOS.".to_string(),
                    "Uses the same CGVirtualDisplayDescriptor / CGVirtualDisplaySettings / CGVirtualDisplayMode pattern as BetterDummy.".to_string(),
                    "Tip: Enable HiDPI (hiDPI = 1) and mirror the virtual dummy onto a sub-4K monitor for crisp Retina scaling.".to_string(),
                ],
                install_hint: None,
            }
        }

        fn list_monitors(&self) -> Result<Vec<VirtualMonitorInfo>> {
            Ok(self.displays.iter().map(|d| d.info.clone()).collect())
        }

        fn create_monitor(&mut self, mut config: VirtualMonitorConfig) -> Result<VirtualMonitorInfo> {
            config.validate()?;
            if !Self::classes_available() {
                return Err(VirtMonError::BackendUnavailable {
                    backend: self.kind().to_string(),
                    reason: "CGVirtualDisplay private classes are not available".to_string(),
                });
            }

            // Guarantee unique (vendorID, productID, serialNum) so WindowServer never
            // collides or replaces an existing virtual monitor.
            config.serial_number = self.allocate_unique_serial(config.serial_number);

            let _pool = AutoreleasePool::new();
            unsafe {
                let desc_cls = get_class("CGVirtualDisplayDescriptor").unwrap();
                let display_cls = get_class("CGVirtualDisplay").unwrap();
                let ns_string_cls = get_class("NSString").unwrap();

                let descriptor = msg0_id(msg0_id(desc_cls, sel("alloc")), sel("init"));
                let (max_w, max_h) = config.max_dimensions();
                let size = config.physical_size_mm();

                let name_c = CString::new(config.name.as_str())
                    .map_err(|_| VirtMonError::InvalidConfig("monitor name contains NUL".into()))?;
                let ns_name =
                    msg1_cstr_id(ns_string_cls, sel("stringWithUTF8String:"), name_c.as_ptr());

                let queue_label =
                    CString::new(format!("io.virtmon.cgvirtualdisplay.{}", config.serial_number))
                        .unwrap();
                let queue = dispatch_queue_create(queue_label.as_ptr(), ptr::null());

                msg1_id_void(descriptor, sel("setName:"), ns_name);
                msg1_u32_void(descriptor, sel("setMaxPixelsWide:"), max_w);
                msg1_u32_void(descriptor, sel("setMaxPixelsHigh:"), max_h);
                msg1_size_void(
                    descriptor,
                    sel("setSizeInMillimeters:"),
                    CGSize {
                        width: size.width_mm,
                        height: size.height_mm,
                    },
                );
                msg1_u32_void(descriptor, sel("setVendorID:"), config.vendor_id);
                msg1_u32_void(descriptor, sel("setProductID:"), config.product_id);

                // macOS 11+ uses `setSerialNum:`; check fallback just in case.
                let serial_sel = sel("setSerialNum:");
                if responds_to(descriptor, serial_sel) {
                    msg1_u32_void(descriptor, serial_sel, config.serial_number);
                } else {
                    let alt_serial = sel("setSerialNumber:");
                    if responds_to(descriptor, alt_serial) {
                        msg1_u32_void(descriptor, alt_serial, config.serial_number);
                    }
                }

                // Set standard sRGB / D65 color primaries so WindowServer initializes color
                // management cleanly on macOS Ventura / Sonoma / Sequoia / newer.
                let red_sel = sel("setRedPrimary:");
                if responds_to(descriptor, red_sel) {
                    msg1_point_void(descriptor, red_sel, CGPoint { x: 0.640, y: 0.330 });
                    msg1_point_void(
                        descriptor,
                        sel("setGreenPrimary:"),
                        CGPoint { x: 0.300, y: 0.600 },
                    );
                    msg1_point_void(
                        descriptor,
                        sel("setBluePrimary:"),
                        CGPoint { x: 0.150, y: 0.060 },
                    );
                    msg1_point_void(
                        descriptor,
                        sel("setWhitePoint:"),
                        CGPoint { x: 0.3127, y: 0.3290 },
                    );
                }

                // macOS class-dump exposes `setDispatchQueue:` (aliased to `queue`).
                let dq_sel = sel("setDispatchQueue:");
                if responds_to(descriptor, dq_sel) {
                    msg1_id_void(descriptor, dq_sel, queue);
                } else {
                    msg1_id_void(descriptor, sel("setQueue:"), queue);
                }

                let display_alloc = msg0_id(display_cls, sel("alloc"));
                let display = msg1_id(display_alloc, sel("initWithDescriptor:"), descriptor);

                msg0_void(descriptor, sel("release"));

                if display.is_null() {
                    if !queue.is_null() {
                        msg0_void(queue, sel("release"));
                    }
                    return Err(VirtMonError::Platform(
                        "CGVirtualDisplay initWithDescriptor: returned nil".to_string(),
                    ));
                }

                let settings = Self::build_settings(&config)?;
                let applied = msg1_id_bool(display, sel("applySettings:"), settings);
                if !applied {
                    msg0_void(display, sel("release"));
                    if !queue.is_null() {
                        msg0_void(queue, sel("release"));
                    }
                    return Err(VirtMonError::Platform(
                        "CGVirtualDisplay applySettings: returned NO".to_string(),
                    ));
                }

                let display_id = msg0_u32(display, sel("displayID"));
                let serial = config.serial_number;
                let info = VirtualMonitorInfo {
                    id: MonitorId::new(),
                    backend: BackendKind::MacOsCgVirtualDisplay,
                    status: MonitorStatus::Active,
                    os_display_id: Some(display_id.to_string()),
                    config,
                    note: Some(format!(
                        "Active via CGVirtualDisplay (displayID={display_id}, serial={serial}). Keep VirtMon running so macOS keeps it connected."
                    )),
                };

                self.displays.push(RetainedDisplay {
                    info: info.clone(),
                    handle: display,
                    queue,
                });

                Ok(info)
            }
        }

        fn update_monitor(
            &mut self,
            id: &MonitorId,
            config: VirtualMonitorConfig,
        ) -> Result<VirtualMonitorInfo> {
            config.validate()?;
            let _pool = AutoreleasePool::new();

            let entry = self
                .displays
                .iter_mut()
                .find(|d| &d.info.id == id)
                .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;

            let settings = Self::build_settings(&config)?;
            let applied = unsafe { msg1_id_bool(entry.handle, sel("applySettings:"), settings) };
            if !applied {
                return Err(VirtMonError::Platform(
                    "CGVirtualDisplay applySettings: failed during update".to_string(),
                ));
            }
            entry.info.config = config;
            Ok(entry.info.clone())
        }

        fn remove_monitor(&mut self, id: &MonitorId) -> Result<()> {
            let idx = self
                .displays
                .iter()
                .position(|d| &d.info.id == id)
                .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;
            // Dropping `RetainedDisplay` releases the CGVirtualDisplay object, disconnecting it.
            self.displays.remove(idx);
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
pub use imp::MacOsVirtualDisplayBackend;

/// Cross-platform stub used when compiling on Windows or Linux.
#[cfg(not(target_os = "macos"))]
pub struct MacOsVirtualDisplayBackend;

#[cfg(not(target_os = "macos"))]
impl MacOsVirtualDisplayBackend {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(not(target_os = "macos"))]
impl Default for MacOsVirtualDisplayBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(target_os = "macos"))]
impl DisplayBackend for MacOsVirtualDisplayBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::MacOsCgVirtualDisplay
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            supports_custom_modes: true,
            supports_hidpi: true,
            supports_positioning: false,
            supports_live_update: true,
            requires_driver_install: false,
            requires_elevated_privileges: false,
            uses_private_api: true,
            notes: "Only runnable on macOS (uses private CoreGraphics CGVirtualDisplay API)."
                .to_string(),
        }
    }

    fn diagnose(&self) -> BackendDiagnostic {
        BackendDiagnostic {
            backend: BackendKind::MacOsCgVirtualDisplay,
            available: false,
            summary: "Not on macOS (run this binary on macOS to use CGVirtualDisplay)".to_string(),
            details: vec![
                "On macOS, VirtMon creates displays identically to BetterDummy using CGVirtualDisplay."
                    .to_string(),
                "No driver installation is required on macOS.".to_string(),
            ],
            install_hint: None,
        }
    }

    fn list_monitors(&self) -> Result<Vec<VirtualMonitorInfo>> {
        Err(VirtMonError::BackendUnavailable {
            backend: self.kind().to_string(),
            reason: "CGVirtualDisplay is only available on macOS".to_string(),
        })
    }

    fn create_monitor(&mut self, _config: VirtualMonitorConfig) -> Result<VirtualMonitorInfo> {
        Err(VirtMonError::BackendUnavailable {
            backend: self.kind().to_string(),
            reason: "CGVirtualDisplay is only available on macOS".to_string(),
        })
    }

    fn update_monitor(
        &mut self,
        _id: &MonitorId,
        _config: VirtualMonitorConfig,
    ) -> Result<VirtualMonitorInfo> {
        Err(VirtMonError::BackendUnavailable {
            backend: self.kind().to_string(),
            reason: "CGVirtualDisplay is only available on macOS".to_string(),
        })
    }

    fn remove_monitor(&mut self, _id: &MonitorId) -> Result<()> {
        Err(VirtMonError::BackendUnavailable {
            backend: self.kind().to_string(),
            reason: "CGVirtualDisplay is only available on macOS".to_string(),
        })
    }
}
