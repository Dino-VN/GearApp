//! Native OS USB/HID hot-plug event watcher (zero-polling while idle).
//!
//! - **macOS:** Uses `IOKit` registry matching notifications (`IOServiceAddMatchingNotification`
//!   for `IOHIDDevice` attach & terminate) on a dedicated `CFRunLoop` thread. Does NOT open any
//!   HID device handle and therefore never triggers macOS Input Monitoring prompts.
//! - **Windows:** Uses `cfgmgr32.dll` `CM_Register_Notification` filtered to
//!   `GUID_DEVINTERFACE_HID` (`CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL` / `REMOVAL`).
//! - **Other platforms:** Gracefully reports `is_event_driven() == false` so the worker falls back
//!   to lightweight periodic topology checks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct HidHotplugWatcher {
    changed: Arc<AtomicBool>,
    event_driven: bool,
    #[cfg(target_os = "macos")]
    _inner: Option<macos::MacOsHotplugGuard>,
    #[cfg(windows)]
    _inner: Option<windows_impl::WindowsHotplugGuard>,
}

impl HidHotplugWatcher {
    #[allow(dead_code)]
    pub fn start() -> Self {
        Self::start_inner(None)
    }

    pub fn start_with_wake(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::start_inner(Some(Arc::new(wake)))
    }

    fn start_inner(wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let changed = Arc::new(AtomicBool::new(false));

        #[cfg(target_os = "macos")]
        {
            match macos::start(changed.clone(), wake) {
                Some(guard) => Self {
                    changed,
                    event_driven: true,
                    _inner: Some(guard),
                },
                None => Self {
                    changed,
                    event_driven: false,
                    _inner: None,
                },
            }
        }

        #[cfg(windows)]
        {
            match windows_impl::start(changed.clone(), wake) {
                Some(guard) => Self {
                    changed,
                    event_driven: true,
                    _inner: Some(guard),
                },
                None => Self {
                    changed,
                    event_driven: false,
                    _inner: None,
                },
            }
        }

        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = wake;
            Self {
                changed,
                event_driven: false,
            }
        }
    }

    /// True when the OS kernel delivers asynchronous USB/HID attach/detach notifications.
    pub fn is_event_driven(&self) -> bool {
        self.event_driven
    }

    /// Atomically consume any pending OS hot-plug notification since the last check.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{c_char, c_void};
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    const K_IO_MAIN_PORT_DEFAULT: u32 = 0;
    const K_IO_RETURN_SUCCESS: i32 = 0;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopGetCurrent() -> *mut c_void;
        fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
        fn CFRunLoopRun();
        fn CFRunLoopStop(rl: *mut c_void);
        fn CFRetain(cf: *mut c_void) -> *mut c_void;
        fn CFRelease(cf: *mut c_void);
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IONotificationPortCreate(main_port: u32) -> *mut c_void;
        fn IONotificationPortDestroy(notify: *mut c_void);
        fn IONotificationPortGetRunLoopSource(notify: *mut c_void) -> *mut c_void;
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceAddMatchingNotification(
            notify_port: *mut c_void,
            notification_type: *const c_char,
            matching: *mut c_void,
            callback: unsafe extern "C" fn(*mut c_void, u32),
            refcon: *mut c_void,
            notification: *mut u32,
        ) -> i32;
        fn IOIteratorNext(iterator: u32) -> u32;
        fn IOObjectRelease(object: u32) -> i32;
    }

    struct CallbackCtx {
        changed: Arc<AtomicBool>,
        armed: AtomicBool,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    }

    fn drain_iterator(iter: u32) -> usize {
        let mut count = 0usize;
        unsafe {
            loop {
                let obj = IOIteratorNext(iter);
                if obj == 0 {
                    break;
                }
                let _ = IOObjectRelease(obj);
                count += 1;
            }
        }
        count
    }

    unsafe extern "C" fn on_io_hid_event(refcon: *mut c_void, iterator: u32) {
        let count = drain_iterator(iterator);
        if count == 0 || refcon.is_null() {
            return;
        }
        let ctx = unsafe { &*(refcon as *const CallbackCtx) };
        if ctx.armed.load(Ordering::Acquire) {
            ctx.changed.store(true, Ordering::Release);
            if let Some(wake) = &ctx.wake {
                wake();
            }
        }
    }

    struct SendPtr(*mut c_void);
    unsafe impl Send for SendPtr {}

    pub struct MacOsHotplugGuard {
        run_loop: SendPtr,
        stopped: Arc<AtomicBool>,
        exited: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for MacOsHotplugGuard {
        fn drop(&mut self) {
            self.stopped.store(true, Ordering::Release);
            if !self.run_loop.0.is_null() {
                unsafe {
                    CFRunLoopStop(self.run_loop.0);
                }
                // Guard against the tiny window where Drop runs before CFRunLoopRun() is entered.
                for _ in 0..50 {
                    if self.exited.load(Ordering::Acquire) {
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(2));
                    unsafe {
                        CFRunLoopStop(self.run_loop.0);
                    }
                }
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
            if !self.run_loop.0.is_null() {
                unsafe {
                    CFRelease(self.run_loop.0);
                }
                self.run_loop.0 = ptr::null_mut();
            }
        }
    }

    pub fn start(
        changed: Arc<AtomicBool>,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Option<MacOsHotplugGuard> {
        let (tx, rx) = mpsc::channel::<Result<SendPtr, ()>>();
        let stopped = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let stopped_bg = stopped.clone();
        let exited_bg = exited.clone();
        let handle = thread::Builder::new()
            .name("gearapp-hid-hotplug".into())
            .spawn(move || unsafe {
                let notify_port = IONotificationPortCreate(K_IO_MAIN_PORT_DEFAULT);
                if notify_port.is_null() {
                    exited_bg.store(true, Ordering::Release);
                    let _ = tx.send(Err(()));
                    return;
                }
                let source = IONotificationPortGetRunLoopSource(notify_port);
                let run_loop = CFRunLoopGetCurrent();
                if source.is_null() || run_loop.is_null() {
                    IONotificationPortDestroy(notify_port);
                    exited_bg.store(true, Ordering::Release);
                    let _ = tx.send(Err(()));
                    return;
                }
                CFRunLoopAddSource(run_loop, source, kCFRunLoopDefaultMode);

                let ctx = Box::new(CallbackCtx {
                    changed,
                    armed: AtomicBool::new(false),
                    wake,
                });
                let ctx_ptr = Box::into_raw(ctx) as *mut c_void;

                let match_add = IOServiceMatching(c"IOHIDDevice".as_ptr());
                let match_rem = IOServiceMatching(c"IOHIDDevice".as_ptr());
                if match_add.is_null() || match_rem.is_null() {
                    if !match_add.is_null() {
                        CFRelease(match_add);
                    }
                    if !match_rem.is_null() {
                        CFRelease(match_rem);
                    }
                    IONotificationPortDestroy(notify_port);
                    drop(Box::from_raw(ctx_ptr as *mut CallbackCtx));
                    exited_bg.store(true, Ordering::Release);
                    let _ = tx.send(Err(()));
                    return;
                }

                let mut added_iter: u32 = 0;
                let mut removed_iter: u32 = 0;
                let r1 = IOServiceAddMatchingNotification(
                    notify_port,
                    c"IOServiceFirstMatch".as_ptr(),
                    match_add,
                    on_io_hid_event,
                    ctx_ptr,
                    &mut added_iter,
                );
                let r2 = IOServiceAddMatchingNotification(
                    notify_port,
                    c"IOServiceTerminate".as_ptr(),
                    match_rem,
                    on_io_hid_event,
                    ctx_ptr,
                    &mut removed_iter,
                );
                if r1 != K_IO_RETURN_SUCCESS || r2 != K_IO_RETURN_SUCCESS {
                    if added_iter != 0 {
                        let _ = IOObjectRelease(added_iter);
                    }
                    if removed_iter != 0 {
                        let _ = IOObjectRelease(removed_iter);
                    }
                    IONotificationPortDestroy(notify_port);
                    drop(Box::from_raw(ctx_ptr as *mut CallbackCtx));
                    exited_bg.store(true, Ordering::Release);
                    let _ = tx.send(Err(()));
                    return;
                }

                // Drain initial iterators to arm notifications without triggering a boot rescan.
                let _ = drain_iterator(added_iter);
                let _ = drain_iterator(removed_iter);
                (*(ctx_ptr as *const CallbackCtx))
                    .armed
                    .store(true, Ordering::Release);

                CFRetain(run_loop);
                let _ = tx.send(Ok(SendPtr(run_loop)));

                // Blocks at 0% CPU until kernel delivers IOKit events or Drop calls CFRunLoopStop.
                if !stopped_bg.load(Ordering::Acquire) {
                    CFRunLoopRun();
                }

                exited_bg.store(true, Ordering::Release);
                let _ = IOObjectRelease(added_iter);
                let _ = IOObjectRelease(removed_iter);
                IONotificationPortDestroy(notify_port);
                drop(Box::from_raw(ctx_ptr as *mut CallbackCtx));
            })
            .ok()?;

        match rx.recv() {
            Ok(Ok(run_loop)) => Some(MacOsHotplugGuard {
                run_loop,
                stopped,
                exited,
                thread: Some(handle),
            }),
            _ => {
                let _ = handle.join();
                None
            }
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const CR_SUCCESS: u32 = 0;
    const CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE: u32 = 0;
    const CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL: u32 = 0;
    const CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL: u32 = 1;

    /// `GUID_DEVINTERFACE_HID` = `{4D1E55B2-F16F-11CF-88CB-001111000030}`
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const GUID_DEVINTERFACE_HID: Guid = Guid {
        data1: 0x4D1E_55B2,
        data2: 0xF16F,
        data3: 0x11CF,
        data4: [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30],
    };

    /// Exact `CM_NOTIFY_FILTER` layout from `cfgmgr32.h`:
    /// `cbSize (4) + Flags (4) + FilterType (4) + Reserved (4) + union[MAX_DEVICE_ID_LEN * 2 = 400] = 416 bytes`.
    #[repr(C)]
    struct CmNotifyFilter {
        cb_size: u32,
        flags: u32,
        filter_type: u32,
        reserved: u32,
        union_bytes: [u8; 400],
    }

    const _: () = assert!(size_of::<CmNotifyFilter>() == 416);

    type CmNotifyCallback = unsafe extern "system" fn(
        h_notify: *mut c_void,
        context: *const c_void,
        action: u32,
        event_data: *const c_void,
        event_data_size: u32,
    ) -> u32;

    #[link(name = "cfgmgr32")]
    unsafe extern "system" {
        fn CM_Register_Notification(
            p_filter: *const CmNotifyFilter,
            p_context: *const c_void,
            p_callback: CmNotifyCallback,
            p_notify_context: *mut *mut c_void,
        ) -> u32;
        fn CM_Unregister_Notification(notify_context: *mut c_void) -> u32;
    }

    struct WindowsCallbackCtx {
        changed: Arc<AtomicBool>,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    }

    unsafe extern "system" fn on_cm_hid_notify(
        _h_notify: *mut c_void,
        context: *const c_void,
        action: u32,
        _event_data: *const c_void,
        _event_data_size: u32,
    ) -> u32 {
        if !context.is_null()
            && matches!(
                action,
                CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL | CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL
            )
        {
            let ctx = unsafe { &*(context as *const WindowsCallbackCtx) };
            ctx.changed.store(true, Ordering::Release);
            if let Some(wake) = &ctx.wake {
                wake();
            }
        }
        0 // ERROR_SUCCESS
    }

    pub struct WindowsHotplugGuard {
        handle: *mut c_void,
        ctx_ptr: *const WindowsCallbackCtx,
    }

    unsafe impl Send for WindowsHotplugGuard {}

    impl Drop for WindowsHotplugGuard {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    let _ = CM_Unregister_Notification(self.handle);
                }
                self.handle = ptr::null_mut();
            }
            if !self.ctx_ptr.is_null() {
                unsafe {
                    drop(Arc::from_raw(self.ctx_ptr));
                }
                self.ctx_ptr = ptr::null();
            }
        }
    }

    pub fn start(
        changed: Arc<AtomicBool>,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Option<WindowsHotplugGuard> {
        let mut filter = CmNotifyFilter {
            cb_size: size_of::<CmNotifyFilter>() as u32,
            flags: 0,
            filter_type: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            reserved: 0,
            union_bytes: [0u8; 400],
        };
        unsafe {
            ptr::copy_nonoverlapping(
                (&GUID_DEVINTERFACE_HID as *const Guid) as *const u8,
                filter.union_bytes.as_mut_ptr(),
                size_of::<Guid>(),
            );
        }

        let ctx_ptr = Arc::into_raw(Arc::new(WindowsCallbackCtx { changed, wake }));
        let mut handle: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            CM_Register_Notification(
                &filter,
                ctx_ptr as *const c_void,
                on_cm_hid_notify,
                &mut handle,
            )
        };
        if rc == CR_SUCCESS && !handle.is_null() {
            Some(WindowsHotplugGuard { handle, ctx_ptr })
        } else {
            unsafe {
                drop(Arc::from_raw(ctx_ptr));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_hotplug_watcher_starts_armed_and_stops_cleanly() {
        let watcher = HidHotplugWatcher::start();
        #[cfg(any(target_os = "macos", windows))]
        assert!(watcher.is_event_driven());
        assert!(!watcher.take_changed());
        drop(watcher);
    }
}
