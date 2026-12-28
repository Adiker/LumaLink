// SPDX-License-Identifier: GPL-3.0-only

//! Desktop session lifecycle watcher (screen lock, unlock, system suspend).
//! Uses existing `zbus` on Linux (ScreenSaver + systemd-logind) and Win32
//! WTS session / power broadcast notifications on Windows, with zero extra
//! dependencies.

use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopEvent {
    Lock,
    Unlock,
    Suspend,
    Resume,
}

pub type Callback = Arc<dyn Fn(DesktopEvent) + Send + Sync + 'static>;

pub struct Watcher {
    inner: platform::PlatformWatcher,
}

impl Watcher {
    pub fn start<F>(handle: &tokio::runtime::Handle, on_event: F) -> Self
    where
        F: Fn(DesktopEvent) + Send + Sync + 'static,
    {
        Self {
            inner: platform::PlatformWatcher::start(handle, Arc::new(on_event)),
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.inner.shutdown();
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Callback, DesktopEvent};
    use futures_util::StreamExt;
    use tokio::sync::oneshot;
    use zbus::{Connection, MatchRule, MessageStream};

    pub struct PlatformWatcher {
        stop_lock: Option<oneshot::Sender<()>>,
        stop_sleep: Option<oneshot::Sender<()>>,
    }

    impl PlatformWatcher {
        pub fn start(handle: &tokio::runtime::Handle, callback: Callback) -> Self {
            let (stop_lock_tx, mut stop_lock_rx) = oneshot::channel::<()>();
            let (stop_sleep_tx, mut stop_sleep_rx) = oneshot::channel::<()>();

            // Session bus: org.freedesktop.ScreenSaver.ActiveChanged(bool)
            let cb_lock = callback.clone();
            handle.spawn(async move {
                let Ok(conn) = Connection::session().await else {
                    return;
                };
                let Ok(rule) = MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .interface("org.freedesktop.ScreenSaver")
                    .and_then(|b| b.member("ActiveChanged"))
                    .map(|b| b.build())
                else {
                    return;
                };
                let Ok(mut stream) = MessageStream::for_match_rule(rule, &conn, Some(16)).await
                else {
                    return;
                };
                loop {
                    tokio::select! {
                        biased;
                        _ = &mut stop_lock_rx => break,
                        msg = stream.next() => {
                            let Some(Ok(msg)) = msg else { break };
                            if let Ok(active) = msg.body().deserialize::<bool>() {
                                cb_lock(if active { DesktopEvent::Lock } else { DesktopEvent::Unlock });
                            }
                        }
                    }
                }
            });

            // System bus: org.freedesktop.login1.Manager.PrepareForSleep(bool)
            handle.spawn(async move {
                let Ok(conn) = Connection::system().await else {
                    return;
                };
                let Ok(rule) = MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .interface("org.freedesktop.login1.Manager")
                    .and_then(|b| b.member("PrepareForSleep"))
                    .map(|b| b.build())
                else {
                    return;
                };
                let Ok(mut stream) = MessageStream::for_match_rule(rule, &conn, Some(16)).await
                else {
                    return;
                };
                loop {
                    tokio::select! {
                        biased;
                        _ = &mut stop_sleep_rx => break,
                        msg = stream.next() => {
                            let Some(Ok(msg)) = msg else { break };
                            if let Ok(sleeping) = msg.body().deserialize::<bool>() {
                                callback(if sleeping {
                                    DesktopEvent::Suspend
                                } else {
                                    DesktopEvent::Resume
                                });
                            }
                        }
                    }
                }
            });

            Self {
                stop_lock: Some(stop_lock_tx),
                stop_sleep: Some(stop_sleep_tx),
            }
        }

        pub fn shutdown(&mut self) {
            if let Some(tx) = self.stop_lock.take() {
                let _ = tx.send(());
            }
            if let Some(tx) = self.stop_sleep.take() {
                let _ = tx.send(());
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{Callback, DesktopEvent};
    use std::{
        ffi::c_void,
        ptr,
        sync::{
            atomic::{AtomicIsize, Ordering},
            mpsc,
        },
        thread,
    };

    type Hwnd = isize;
    type Hinstance = isize;
    type Lresult = isize;
    type Wparam = usize;
    type Lparam = isize;

    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_POWERBROADCAST: u32 = 0x0218;
    const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
    const PBT_APMSUSPEND: usize = 0x0004;
    const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
    const WTS_SESSION_LOCK: usize = 0x7;
    const WTS_SESSION_UNLOCK: usize = 0x8;
    const NOTIFY_FOR_THIS_SESSION: u32 = 0;
    const GWLP_USERDATA: i32 = -21;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            hwnd_parent: Hwnd,
            h_menu: isize,
            h_instance: Hinstance,
            lp_param: *mut c_void,
        ) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
        fn PostMessageW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> i32;
        fn PostQuitMessage(exit_code: i32);
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn SetWindowLongPtrW(hwnd: Hwnd, n_index: i32, dw_new_long: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: Hwnd, n_index: i32) -> isize;
    }

    #[link(name = "wtsapi32")]
    unsafe extern "system" {
        fn WTSRegisterSessionNotification(hwnd: Hwnd, dw_flags: u32) -> i32;
        fn WTSUnRegisterSessionNotification(hwnd: Hwnd) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: Hwnd,
        msg: u32,
        w_param: Wparam,
        l_param: Lparam,
    ) -> Lresult {
        let cb_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Callback;
        match msg {
            WM_WTSSESSION_CHANGE if !cb_ptr.is_null() => {
                let cb = unsafe { &*cb_ptr };
                match w_param {
                    WTS_SESSION_LOCK => cb(DesktopEvent::Lock),
                    WTS_SESSION_UNLOCK => cb(DesktopEvent::Unlock),
                    _ => {}
                }
                return 0;
            }
            WM_POWERBROADCAST if !cb_ptr.is_null() => {
                let cb = unsafe { &*cb_ptr };
                match w_param {
                    PBT_APMSUSPEND => {
                        cb(DesktopEvent::Suspend);
                        return 0;
                    }
                    PBT_APMRESUMEAUTOMATIC => {
                        cb(DesktopEvent::Resume);
                        return 0;
                    }
                    _ => {}
                }
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            WM_DESTROY => {
                unsafe {
                    WTSUnRegisterSessionNotification(hwnd);
                    PostQuitMessage(0);
                }
                return 0;
            }
            _ => {}
        }
        unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
    }

    pub struct PlatformWatcher {
        hwnd: AtomicIsize,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl PlatformWatcher {
        pub fn start(_handle: &tokio::runtime::Handle, callback: Callback) -> Self {
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Hwnd>(1);
            let worker = thread::Builder::new()
                .name("lumalink-desktop".into())
                .spawn(move || unsafe {
                    let h_instance = GetModuleHandleW(ptr::null());
                    let class_name = wide("LumaLinkDesktopWatcher");
                    let wc = WndClassW {
                        style: 0,
                        lpfn_wnd_proc: wnd_proc,
                        cb_cls_extra: 0,
                        cb_wnd_extra: 0,
                        h_instance,
                        h_icon: 0,
                        h_cursor: 0,
                        hbr_background: 0,
                        lpsz_menu_name: ptr::null(),
                        lpsz_class_name: class_name.as_ptr(),
                    };
                    RegisterClassW(&wc);
                    let hwnd = CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        class_name.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        h_instance,
                        ptr::null_mut(),
                    );
                    if hwnd == 0 {
                        let _ = ready_tx.send(0);
                        return;
                    }
                    let raw = Box::into_raw(Box::new(callback));
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
                    WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
                    let _ = ready_tx.send(hwnd);

                    let mut msg = std::mem::zeroed::<Msg>();
                    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(raw));
                })
                .ok();
            let hwnd = ready_rx.recv().unwrap_or(0);
            Self {
                hwnd: AtomicIsize::new(hwnd),
                worker,
            }
        }

        pub fn shutdown(&mut self) {
            let hwnd = self.hwnd.swap(0, Ordering::SeqCst);
            if hwnd != 0 {
                unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use super::Callback;

    pub struct PlatformWatcher;

    impl PlatformWatcher {
        pub fn start(_handle: &tokio::runtime::Handle, _callback: Callback) -> Self {
            Self
        }

        pub fn shutdown(&mut self) {}
    }
}
