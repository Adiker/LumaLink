// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Arc, RwLock};

pub const MAX_TRAY_SCENES: usize = 16;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const TRAY_TOOLTIP: &str = "LumaLink";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    Power(bool),
    Scene(String),
    SleepOff,
    Quit,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct TrayState {
    pub scenes: Vec<String>,
    pub status_line: String,
    pub sleep_active: bool,
}

type Callback = Arc<dyn Fn(TrayAction) + Send + Sync + 'static>;
type SharedState = Arc<RwLock<TrayState>>;

pub struct Tray {
    state: SharedState,
    inner: platform::PlatformTray,
}

impl Tray {
    pub fn start<F>(initial: TrayState, on_action: F) -> Result<Self, String>
    where
        F: Fn(TrayAction) + Send + Sync + 'static,
    {
        let mut initial = initial;
        initial.scenes.truncate(MAX_TRAY_SCENES);
        let state = Arc::new(RwLock::new(initial));
        let inner = platform::PlatformTray::start(state.clone(), Arc::new(on_action))?;
        Ok(Self { state, inner })
    }

    pub fn update_state(&self, mut next: TrayState) {
        next.scenes.truncate(MAX_TRAY_SCENES);
        let changed = {
            let mut guard = self.state.write().unwrap();
            if *guard == next {
                false
            } else {
                *guard = next;
                true
            }
        };
        if changed {
            self.inner.refresh_labels();
        }
    }

    pub fn refresh_labels(&self) {
        self.inner.refresh_labels();
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.inner.shutdown();
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn icon_pixmap() -> (i32, i32, Vec<u8>) {
    const SIZE: i32 = 22;
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32 - 1.0) / 2.0;
    let outer_r = center - 0.5;
    let inner_r = 4.2f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * SIZE + x) * 4) as usize;
            if dist <= outer_r {
                let t = ((x + y) as f32 / (2.0 * (SIZE - 1) as f32)).clamp(0.0, 1.0);
                // Brand gradient #00a99f -> #5645dc with a crisp white center dot.
                let (r, g, b) = if dist <= inner_r {
                    (255u8, 255u8, 255u8)
                } else {
                    let r = (0.0 + t * 86.0) as u8;
                    let g = (169.0 - t * 100.0) as u8;
                    let b = (159.0 + t * 61.0) as u8;
                    (r, g, b)
                };
                let alpha = if dist > outer_r - 1.0 {
                    ((outer_r - dist).clamp(0.0, 1.0) * 255.0) as u8
                } else {
                    255u8
                };
                // StatusNotifierItem IconPixmap uses network byte order ARGB32.
                data[idx] = alpha;
                data[idx + 1] = r;
                data[idx + 2] = g;
                data[idx + 3] = b;
            }
        }
    }
    (SIZE, SIZE, data)
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Callback, SharedState, TrayAction, TrayState, icon_pixmap};
    use std::{
        collections::HashMap,
        sync::{
            Arc,
            atomic::{AtomicU32, AtomicU64, Ordering},
            mpsc,
        },
        thread,
    };
    use zbus::{
        connection, interface,
        object_server::SignalEmitter,
        zvariant::{ObjectPath, OwnedValue, Value},
    };

    enum TrayCmd {
        Refresh,
        Stop,
    }

    static INSTANCE: AtomicU64 = AtomicU64::new(1);

    const MENU_SHOW_HIDE: i32 = 1;
    const MENU_POWER_ON: i32 = 2;
    const MENU_POWER_OFF: i32 = 3;
    const MENU_SEP: i32 = 4;
    const MENU_QUIT: i32 = 5;
    const MENU_SLEEP_OFF: i32 = 6;
    const MENU_STATUS: i32 = 10;
    const MENU_SCENES: i32 = 11;
    const MENU_SCENE_BASE: i32 = 1000;

    type IconPixmap = (i32, i32, Vec<u8>);
    pub(super) type ToolTip = (String, Vec<IconPixmap>, String, String);

    pub(super) fn tooltip_payload() -> ToolTip {
        (
            String::new(),
            Vec::new(),
            super::TRAY_TOOLTIP.to_string(),
            String::new(),
        )
    }

    struct StatusNotifierItem {
        callback: Callback,
        pixmap: IconPixmap,
    }

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl StatusNotifierItem {
        #[zbus(property)]
        fn category(&self) -> &str {
            "ApplicationStatus"
        }

        #[zbus(property)]
        fn id(&self) -> &str {
            "lumalink"
        }

        #[zbus(property)]
        fn title(&self) -> &str {
            "LumaLink"
        }

        #[zbus(property)]
        fn status(&self) -> &str {
            "Active"
        }

        #[zbus(property)]
        fn window_id(&self) -> i32 {
            0
        }

        #[zbus(property)]
        fn icon_name(&self) -> &str {
            ""
        }

        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<IconPixmap> {
            vec![self.pixmap.clone()]
        }

        #[zbus(property)]
        fn tool_tip(&self) -> ToolTip {
            tooltip_payload()
        }

        #[zbus(property)]
        fn item_is_menu(&self) -> bool {
            false
        }

        #[zbus(property)]
        fn menu(&self) -> ObjectPath<'static> {
            ObjectPath::from_static_str_unchecked("/MenuBar")
        }

        fn activate(&self, _x: i32, _y: i32) {
            (self.callback)(TrayAction::ToggleWindow);
        }

        fn secondary_activate(&self, _x: i32, _y: i32) {
            (self.callback)(TrayAction::ToggleWindow);
        }

        fn context_menu(&self, _x: i32, _y: i32) {}

        fn scroll(&self, _delta: i32, _orientation: &str) {}
    }

    struct DbusMenu {
        state: SharedState,
        callback: Callback,
        revision: Arc<AtomicU32>,
    }

    type MenuProps = HashMap<String, OwnedValue>;
    type MenuItem = (i32, MenuProps, Vec<OwnedValue>);

    fn props(entries: &[(&str, Value<'_>)]) -> MenuProps {
        let mut map = HashMap::new();
        for (k, v) in entries {
            if let Ok(owned) =
                OwnedValue::try_from(v.try_clone().unwrap_or_else(|_| Value::from("")))
            {
                map.insert((*k).to_string(), owned);
            }
        }
        map
    }

    fn item_props(id: i32, state: &TrayState) -> MenuProps {
        if id >= MENU_SCENE_BASE {
            let idx = (id - MENU_SCENE_BASE) as usize;
            if let Some(name) = state.scenes.get(idx) {
                return props(&[
                    ("label", Value::from(name.as_str())),
                    ("enabled", Value::from(true)),
                    ("visible", Value::from(true)),
                ]);
            }
            return HashMap::new();
        }
        match id {
            0 => props(&[("children-display", Value::from("submenu"))]),
            MENU_STATUS => {
                let label = if state.status_line.is_empty() {
                    "LumaLink".to_string()
                } else {
                    format!("LumaLink · {}", state.status_line)
                };
                props(&[
                    ("label", Value::from(label)),
                    ("enabled", Value::from(false)),
                    ("visible", Value::from(true)),
                ])
            }
            MENU_SHOW_HIDE => props(&[
                (
                    "label",
                    Value::from(crate::i18n::text(
                        "Pokaż / Ukryj LumaLink",
                        "Show / Hide LumaLink",
                    )),
                ),
                ("enabled", Value::from(true)),
                ("visible", Value::from(true)),
            ]),
            MENU_POWER_ON => props(&[
                (
                    "label",
                    Value::from(crate::i18n::text("Włącz światło", "Power on")),
                ),
                ("enabled", Value::from(true)),
                ("visible", Value::from(true)),
            ]),
            MENU_POWER_OFF => props(&[
                (
                    "label",
                    Value::from(crate::i18n::text("Wyłącz światło", "Power off")),
                ),
                ("enabled", Value::from(true)),
                ("visible", Value::from(true)),
            ]),
            MENU_SCENES => props(&[
                ("label", Value::from(crate::i18n::text("Sceny", "Scenes"))),
                ("children-display", Value::from("submenu")),
                ("enabled", Value::from(true)),
                ("visible", Value::from(!state.scenes.is_empty())),
            ]),
            MENU_SLEEP_OFF => props(&[
                (
                    "label",
                    Value::from(crate::i18n::text(
                        "Anuluj wyłącznik czasowy",
                        "Cancel sleep timer",
                    )),
                ),
                ("enabled", Value::from(true)),
                ("visible", Value::from(state.sleep_active)),
            ]),
            MENU_SEP => props(&[
                ("type", Value::from("separator")),
                ("visible", Value::from(true)),
            ]),
            MENU_QUIT => props(&[
                ("label", Value::from(crate::i18n::text("Zakończ", "Quit"))),
                ("enabled", Value::from(true)),
                ("visible", Value::from(true)),
            ]),
            _ => HashMap::new(),
        }
    }

    fn node(id: i32, state: &TrayState, children: Vec<OwnedValue>) -> OwnedValue {
        let tuple: MenuItem = (id, item_props(id, state), children);
        OwnedValue::try_from(Value::from(tuple)).expect("dbusmenu tuple converts to OwnedValue")
    }

    fn scene_children(state: &TrayState) -> Vec<OwnedValue> {
        (0..state.scenes.len())
            .map(|idx| node(MENU_SCENE_BASE + idx as i32, state, Vec::new()))
            .collect()
    }

    #[interface(name = "com.canonical.dbusmenu")]
    impl DbusMenu {
        #[zbus(property)]
        fn version(&self) -> u32 {
            3
        }

        #[zbus(property)]
        fn text_direction(&self) -> &str {
            "ltr"
        }

        #[zbus(property)]
        fn status(&self) -> &str {
            "normal"
        }

        #[zbus(property)]
        fn icon_theme_path(&self) -> Vec<String> {
            Vec::new()
        }

        fn get_layout(
            &self,
            parent_id: i32,
            _recursion_depth: i32,
            _property_names: Vec<String>,
        ) -> (u32, MenuItem) {
            let state = self.state.read().unwrap().clone();
            let children = match parent_id {
                0 => {
                    let mut items = vec![
                        node(MENU_STATUS, &state, Vec::new()),
                        node(MENU_SHOW_HIDE, &state, Vec::new()),
                        node(MENU_POWER_ON, &state, Vec::new()),
                        node(MENU_POWER_OFF, &state, Vec::new()),
                    ];
                    if !state.scenes.is_empty() {
                        items.push(node(MENU_SCENES, &state, scene_children(&state)));
                    }
                    if state.sleep_active {
                        items.push(node(MENU_SLEEP_OFF, &state, Vec::new()));
                    }
                    items.push(node(MENU_SEP, &state, Vec::new()));
                    items.push(node(MENU_QUIT, &state, Vec::new()));
                    items
                }
                MENU_SCENES => scene_children(&state),
                _ => Vec::new(),
            };
            let rev = self.revision.load(Ordering::Relaxed);
            (rev, (parent_id, item_props(parent_id, &state), children))
        }

        fn get_group_properties(
            &self,
            ids: Vec<i32>,
            _property_names: Vec<String>,
        ) -> Vec<(i32, MenuProps)> {
            let state = self.state.read().unwrap().clone();
            ids.into_iter()
                .map(|id| (id, item_props(id, &state)))
                .collect()
        }

        fn get_property(&self, id: i32, name: &str) -> OwnedValue {
            let state = self.state.read().unwrap().clone();
            item_props(id, &state)
                .remove(name)
                .unwrap_or_else(|| OwnedValue::try_from(Value::from("")).unwrap())
        }

        fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
            if event_id != "clicked" {
                return;
            }
            if id >= MENU_SCENE_BASE {
                let idx = (id - MENU_SCENE_BASE) as usize;
                let scene = self.state.read().unwrap().scenes.get(idx).cloned();
                if let Some(name) = scene {
                    (self.callback)(TrayAction::Scene(name));
                }
                return;
            }
            match id {
                MENU_SHOW_HIDE => (self.callback)(TrayAction::ToggleWindow),
                MENU_POWER_ON => (self.callback)(TrayAction::Power(true)),
                MENU_POWER_OFF => (self.callback)(TrayAction::Power(false)),
                MENU_SLEEP_OFF => (self.callback)(TrayAction::SleepOff),
                MENU_QUIT => (self.callback)(TrayAction::Quit),
                _ => {}
            }
        }

        fn event_group(&self, events: Vec<(i32, String, Value<'_>, u32)>) -> Vec<i32> {
            for (id, event_id, data, ts) in events {
                self.event(id, &event_id, data, ts);
            }
            Vec::new()
        }

        fn about_to_show(&self, _id: i32) -> bool {
            false
        }

        fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
            (Vec::new(), Vec::new())
        }

        #[zbus(signal)]
        async fn layout_updated(
            emitter: &SignalEmitter<'_>,
            revision: u32,
            parent: i32,
        ) -> zbus::Result<()>;
    }

    pub struct PlatformTray {
        cmd_tx: Option<tokio::sync::mpsc::UnboundedSender<TrayCmd>>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl PlatformTray {
        pub fn start(state: SharedState, callback: Callback) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
            let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<TrayCmd>();
            let seq = INSTANCE.fetch_add(1, Ordering::Relaxed);
            let service = format!("org.kde.StatusNotifierItem-{}-{seq}", std::process::id());
            let worker = thread::Builder::new()
                .name("lumalink-tray".into())
                .spawn(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };
                    rt.block_on(async move {
                        let revision = Arc::new(AtomicU32::new(1));
                        let sni = StatusNotifierItem {
                            callback: callback.clone(),
                            pixmap: icon_pixmap(),
                        };
                        let menu = DbusMenu {
                            state,
                            callback,
                            revision: revision.clone(),
                        };
                        let builder = match connection::Builder::session()
                            .and_then(|b| b.name(service.as_str()))
                            .and_then(|b| b.serve_at("/StatusNotifierItem", sni))
                            .and_then(|b| b.serve_at("/MenuBar", menu))
                        {
                            Ok(b) => b,
                            Err(e) => {
                                let _ = ready_tx.send(Err(e.to_string()));
                                return;
                            }
                        };
                        let conn = match builder.build().await {
                            Ok(conn) => conn,
                            Err(e) => {
                                let _ = ready_tx.send(Err(e.to_string()));
                                return;
                            }
                        };
                        let reg = conn
                            .call_method(
                                Some("org.kde.StatusNotifierWatcher"),
                                "/StatusNotifierWatcher",
                                Some("org.kde.StatusNotifierWatcher"),
                                "RegisterStatusNotifierItem",
                                &(service.as_str(),),
                            )
                            .await;
                        if let Err(e) = reg {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                        let _ = ready_tx.send(Ok(()));
                        while let Some(cmd) = cmd_rx.recv().await {
                            match cmd {
                                TrayCmd::Refresh => {
                                    let rev = revision.fetch_add(1, Ordering::Relaxed) + 1;
                                    if let Ok(iface) = conn
                                        .object_server()
                                        .interface::<_, DbusMenu>("/MenuBar")
                                        .await
                                    {
                                        let _ = DbusMenu::layout_updated(
                                            iface.signal_emitter(),
                                            rev,
                                            0,
                                        )
                                        .await;
                                    }
                                }
                                TrayCmd::Stop => break,
                            }
                        }
                        drop(conn);
                    });
                })
                .map_err(|e| e.to_string())?;
            match ready_rx.recv() {
                Ok(Ok(())) => Ok(Self {
                    cmd_tx: Some(cmd_tx),
                    worker: Some(worker),
                }),
                Ok(Err(e)) => {
                    let _ = worker.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = worker.join();
                    Err("Tray thread exited unexpectedly.".into())
                }
            }
        }

        pub fn refresh_labels(&self) {
            if let Some(tx) = &self.cmd_tx {
                let _ = tx.send(TrayCmd::Refresh);
            }
        }

        pub fn shutdown(&mut self) {
            if let Some(tx) = self.cmd_tx.take() {
                let _ = tx.send(TrayCmd::Stop);
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{Callback, SharedState, TrayAction, icon_pixmap};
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
    type Hicon = isize;
    type Hmenu = isize;
    type Lresult = isize;
    type Wparam = usize;
    type Lparam = isize;

    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_COMMAND: u32 = 0x0111;
    const WM_USER: u32 = 0x0400;
    const WM_TRAYICON: u32 = WM_USER + 1;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONUP: u32 = 0x0205;

    const NIM_ADD: u32 = 0x0000_0000;
    const NIM_DELETE: u32 = 0x0000_0002;
    const NIF_MESSAGE: u32 = 0x0000_0001;
    const NIF_ICON: u32 = 0x0000_0002;
    const NIF_TIP: u32 = 0x0000_0004;

    const MF_STRING: u32 = 0x0000_0000;
    const MF_GRAYED: u32 = 0x0000_0001;
    const MF_POPUP: u32 = 0x0000_0010;
    const MF_SEPARATOR: u32 = 0x0000_0800;
    const TPM_BOTTOMALIGN: u32 = 0x0020;
    const TPM_LEFTALIGN: u32 = 0x0000;

    const IDI_APPLICATION: *const u16 = 32512 as *const u16;
    const GWLP_USERDATA: i32 = -21;

    const CMD_TOGGLE: usize = 1001;
    const CMD_POWER_ON: usize = 1002;
    const CMD_POWER_OFF: usize = 1003;
    const CMD_QUIT: usize = 1004;
    const CMD_SLEEP_OFF: usize = 1005;
    const CMD_SCENE_BASE: usize = 2000;

    struct TrayContext {
        state: SharedState,
        callback: Callback,
    }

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
        h_icon: Hicon,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: Hwnd,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: Hicon,
        sz_tip: [u16; 128],
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct IconInfo {
        f_icon: i32,
        x_hotspot: u32,
        y_hotspot: u32,
        hbm_mask: isize,
        hbm_color: isize,
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateDIBSection(
            hdc: isize,
            pbmi: *const BitmapInfoHeader,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            h_section: isize,
            offset: u32,
        ) -> isize;
        fn CreateBitmap(
            n_width: i32,
            n_height: i32,
            n_planes: u32,
            n_bit_count: u32,
            lp_bits: *const c_void,
        ) -> isize;
        fn DeleteObject(ho: isize) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateIconIndirect(piconinfo: *const IconInfo) -> Hicon;
        fn DestroyIcon(h_icon: Hicon) -> i32;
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
            h_menu: Hmenu,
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
        fn LoadIconW(h_instance: Hinstance, lp_icon_name: *const u16) -> Hicon;
        fn CreatePopupMenu() -> Hmenu;
        fn AppendMenuW(
            h_menu: Hmenu,
            u_flags: u32,
            u_id_new_item: usize,
            lp_new_item: *const u16,
        ) -> i32;
        fn TrackPopupMenu(
            h_menu: Hmenu,
            u_flags: u32,
            x: i32,
            y: i32,
            n_reserved: i32,
            hwnd: Hwnd,
            prc_rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(h_menu: Hmenu) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn SetWindowLongPtrW(hwnd: Hwnd, n_index: i32, dw_new_long: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: Hwnd, n_index: i32) -> isize;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconW(dw_message: u32, lp_data: *mut NotifyIconDataW) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    }

    unsafe fn create_brand_icon() -> (Hicon, bool) {
        let (w, h, argb) = icon_pixmap();
        let hdr = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: w,
            bi_height: -h,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let color_bmp = unsafe { CreateDIBSection(0, &hdr, 0, &mut bits, 0, 0) };
        if color_bmp == 0 || bits.is_null() {
            return (unsafe { LoadIconW(0, IDI_APPLICATION) }, false);
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize) };
        for (src_px, dst_px) in argb
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            dst_px[0] = src_px[3];
            dst_px[1] = src_px[2];
            dst_px[2] = src_px[1];
            dst_px[3] = src_px[0];
        }
        let mask_bmp = unsafe { CreateBitmap(w, h, 1, 1, ptr::null()) };
        if mask_bmp == 0 {
            unsafe { DeleteObject(color_bmp) };
            return (unsafe { LoadIconW(0, IDI_APPLICATION) }, false);
        }
        let info = IconInfo {
            f_icon: 1,
            x_hotspot: 0,
            y_hotspot: 0,
            hbm_mask: mask_bmp,
            hbm_color: color_bmp,
        };
        let icon = unsafe { CreateIconIndirect(&info) };
        unsafe {
            DeleteObject(mask_bmp);
            DeleteObject(color_bmp);
        }
        if icon != 0 {
            (icon, true)
        } else {
            (unsafe { LoadIconW(0, IDI_APPLICATION) }, false)
        }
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
        let ctx_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const TrayContext;
        match msg {
            WM_TRAYICON => {
                let event = (l_param as u32) & 0xFFFF;
                if event == WM_LBUTTONUP {
                    if !ctx_ptr.is_null() {
                        let ctx = unsafe { &*ctx_ptr };
                        (ctx.callback)(TrayAction::ToggleWindow);
                    }
                    return 0;
                }
                if event == WM_RBUTTONUP {
                    let state = if !ctx_ptr.is_null() {
                        let ctx = unsafe { &*ctx_ptr };
                        ctx.state.read().unwrap().clone()
                    } else {
                        Default::default()
                    };
                    unsafe {
                        let menu = CreatePopupMenu();
                        if menu != 0 {
                            let status_txt = if state.status_line.is_empty() {
                                wide("LumaLink")
                            } else {
                                wide(&format!("LumaLink · {}", state.status_line))
                            };
                            let show = wide(crate::i18n::text(
                                "Pokaż / Ukryj LumaLink",
                                "Show / Hide LumaLink",
                            ));
                            let on = wide(crate::i18n::text("Włącz światło", "Power on"));
                            let off = wide(crate::i18n::text("Wyłącz światło", "Power off"));
                            let quit = wide(crate::i18n::text("Zakończ", "Quit"));
                            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, status_txt.as_ptr());
                            AppendMenuW(menu, MF_STRING, CMD_TOGGLE, show.as_ptr());
                            AppendMenuW(menu, MF_STRING, CMD_POWER_ON, on.as_ptr());
                            AppendMenuW(menu, MF_STRING, CMD_POWER_OFF, off.as_ptr());
                            if !state.scenes.is_empty() {
                                let sub = CreatePopupMenu();
                                if sub != 0 {
                                    for (idx, name) in state.scenes.iter().enumerate() {
                                        let label = wide(name);
                                        AppendMenuW(
                                            sub,
                                            MF_STRING,
                                            CMD_SCENE_BASE + idx,
                                            label.as_ptr(),
                                        );
                                    }
                                    let scenes_lbl = wide(crate::i18n::text("Sceny", "Scenes"));
                                    AppendMenuW(
                                        menu,
                                        MF_STRING | MF_POPUP,
                                        sub as usize,
                                        scenes_lbl.as_ptr(),
                                    );
                                }
                            }
                            if state.sleep_active {
                                let sleep_lbl = wide(crate::i18n::text(
                                    "Anuluj wyłącznik czasowy",
                                    "Cancel sleep timer",
                                ));
                                AppendMenuW(menu, MF_STRING, CMD_SLEEP_OFF, sleep_lbl.as_ptr());
                            }
                            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                            AppendMenuW(menu, MF_STRING, CMD_QUIT, quit.as_ptr());
                            let mut pt = Point { x: 0, y: 0 };
                            GetCursorPos(&mut pt);
                            SetForegroundWindow(hwnd);
                            TrackPopupMenu(
                                menu,
                                TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                                pt.x,
                                pt.y,
                                0,
                                hwnd,
                                ptr::null(),
                            );
                            DestroyMenu(menu);
                        }
                    }
                    return 0;
                }
            }
            WM_COMMAND => {
                if !ctx_ptr.is_null() {
                    let ctx = unsafe { &*ctx_ptr };
                    let cmd = w_param & 0xFFFF;
                    if cmd >= CMD_SCENE_BASE {
                        let idx = cmd - CMD_SCENE_BASE;
                        let scene = ctx.state.read().unwrap().scenes.get(idx).cloned();
                        if let Some(name) = scene {
                            (ctx.callback)(TrayAction::Scene(name));
                        }
                    } else {
                        match cmd {
                            CMD_TOGGLE => (ctx.callback)(TrayAction::ToggleWindow),
                            CMD_POWER_ON => (ctx.callback)(TrayAction::Power(true)),
                            CMD_POWER_OFF => (ctx.callback)(TrayAction::Power(false)),
                            CMD_SLEEP_OFF => (ctx.callback)(TrayAction::SleepOff),
                            CMD_QUIT => (ctx.callback)(TrayAction::Quit),
                            _ => {}
                        }
                    }
                }
                return 0;
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            WM_DESTROY => {
                unsafe {
                    let mut nid = NotifyIconDataW {
                        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
                        hwnd,
                        u_id: 1,
                        u_flags: 0,
                        u_callback_message: 0,
                        h_icon: 0,
                        sz_tip: [0; 128],
                    };
                    Shell_NotifyIconW(NIM_DELETE, &mut nid);
                    PostQuitMessage(0);
                }
                return 0;
            }
            _ => {}
        }
        unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
    }

    pub struct PlatformTray {
        hwnd: AtomicIsize,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl PlatformTray {
        pub fn start(state: SharedState, callback: Callback) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<Hwnd, String>>(1);
            let worker = thread::Builder::new()
                .name("lumalink-tray".into())
                .spawn(move || unsafe {
                    let h_instance = GetModuleHandleW(ptr::null());
                    let class_name = wide("LumaLinkTrayWindow");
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
                        let _ = ready_tx.send(Err("Failed to create tray message window.".into()));
                        return;
                    }
                    let boxed = Box::new(TrayContext { state, callback });
                    let raw = Box::into_raw(boxed);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);

                    let mut tip = [0u16; 128];
                    for (slot, ch) in tip.iter_mut().zip(super::TRAY_TOOLTIP.encode_utf16()) {
                        *slot = ch;
                    }
                    let (h_icon, owned_icon) = create_brand_icon();
                    let mut nid = NotifyIconDataW {
                        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
                        hwnd,
                        u_id: 1,
                        u_flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                        u_callback_message: WM_TRAYICON,
                        h_icon,
                        sz_tip: tip,
                    };
                    if Shell_NotifyIconW(NIM_ADD, &mut nid) == 0 {
                        if owned_icon {
                            DestroyIcon(h_icon);
                        }
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        drop(Box::from_raw(raw));
                        DestroyWindow(hwnd);
                        let _ = ready_tx.send(Err("Shell_NotifyIconW failed.".into()));
                        return;
                    }
                    let _ = ready_tx.send(Ok(hwnd));

                    let mut msg = std::mem::zeroed::<Msg>();
                    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if owned_icon {
                        DestroyIcon(h_icon);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(raw));
                })
                .map_err(|e| e.to_string())?;
            match ready_rx.recv() {
                Ok(Ok(hwnd)) => Ok(Self {
                    hwnd: AtomicIsize::new(hwnd),
                    worker: Some(worker),
                }),
                Ok(Err(e)) => {
                    let _ = worker.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = worker.join();
                    Err("Tray thread exited unexpectedly.".into())
                }
            }
        }

        pub fn refresh_labels(&self) {}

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
    use super::{Callback, SharedState};

    pub struct PlatformTray;

    impl PlatformTray {
        pub fn start(_state: SharedState, _callback: Callback) -> Result<Self, String> {
            Err("System tray is not supported on this platform.".into())
        }

        pub fn refresh_labels(&self) {}

        pub fn shutdown(&mut self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_TRAY_SCENES, TrayState, icon_pixmap};

    #[test]
    fn tray_icon_pixmap_is_22x22_argb32() {
        let (w, h, bytes) = icon_pixmap();
        assert_eq!((w, h), (22, 22));
        assert_eq!(bytes.len(), (w * h * 4) as usize);
        // Center pixel should be opaque white.
        let center = ((11 * 22 + 11) * 4) as usize;
        assert_eq!(&bytes[center..center + 4], &[255, 255, 255, 255]);
        // Corner pixel (0,0) should be transparent.
        assert_eq!(bytes[0], 0);
    }

    #[test]
    fn tray_state_tracks_scenes_and_status() {
        let mut s = TrayState {
            scenes: (0..20).map(|i| format!("Scene {i}")).collect(),
            status_line: "Ready".into(),
            sleep_active: true,
        };
        s.scenes.truncate(MAX_TRAY_SCENES);
        assert_eq!(s.scenes.len(), MAX_TRAY_SCENES);
        assert!(s.sleep_active);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn status_notifier_tooltip_exposes_lumalink() {
        use zbus::zvariant::Type;

        let tip = super::platform::tooltip_payload();
        assert_eq!(
            <super::platform::ToolTip as Type>::SIGNATURE.to_string(),
            "(sa(iiay)ss)"
        );
        assert_eq!(tip.2, "LumaLink");
    }
}
