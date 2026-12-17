use crate::config::{append_log, local_timestamp_string, Config};
use crate::gaia::{resolve_target_addr, GaiaSession, Up6Status};
use crate::power::{
    self, PowerBroadcastSetting, DEVICE_NOTIFY_WINDOW_HANDLE, GUID_CONSOLE_DISPLAY_STATE,
    PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST,
};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---- Win32 constants ----
const WM_DESTROY: u32 = 0x0002;
const WM_ENDSESSION: u32 = 0x0016;
const WM_COMMAND: u32 = 0x0111;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_APP: u32 = 0x8000;
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_REFRESH_UI: u32 = WM_APP + 2;

const NIM_ADD: u32 = 0x00000000;
const NIM_MODIFY: u32 = 0x00000001;
const NIM_DELETE: u32 = 0x00000002;

const NIF_MESSAGE: u32 = 0x00000001;
const NIF_ICON: u32 = 0x00000002;
const NIF_TIP: u32 = 0x00000004;
const NIF_INFO: u32 = 0x00000010;
const NIIF_INFO: u32 = 0x00000001;
const NIIF_WARNING: u32 = 0x00000002;
const NIIF_ERROR: u32 = 0x00000003;

const MF_STRING: u32 = 0x00000000;
const MF_GRAYED: u32 = 0x00000001;
const MF_DISABLED: u32 = 0x00000002;
const MF_CHECKED: u32 = 0x00000008;
const MF_SEPARATOR: u32 = 0x00000800;

const TPM_RIGHTALIGN: u32 = 0x0008;
const TPM_BOTTOMALIGN: u32 = 0x0020;
const TPM_RIGHTBUTTON: u32 = 0x0002;

const SW_SHOWNORMAL: i32 = 1;
const ERROR_ALREADY_EXISTS: u32 = 183;

const HKEY_CURRENT_USER: isize = 0x80000001u32 as isize;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const REG_SZ: u32 = 1;

const IDM_CHECK_NOW: usize = 1001;
const IDM_TOGGLE_AUTO: usize = 1002;
const IDM_FORCE_ON: usize = 1003;
const IDM_FORCE_OFF: usize = 1004;
const IDM_TOGGLE_AUTOSTART: usize = 1005;
const IDM_OPEN_CONFIG: usize = 1006;
const IDM_OPEN_LOG: usize = 1007;
const IDM_EXIT: usize = 1008;
const IDM_TOGGLE_SILENT_ROUTINE: usize = 1009;
const IDM_TOGGLE_AFK_HOOK: usize = 1010;

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
    lprivate: u32,
}

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: *mut c_void,
    h_icon: *mut c_void,
    h_cursor: *mut c_void,
    hbr_background: *mut c_void,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: *mut c_void,
}

#[repr(C)]
struct NotifyIconDataW {
    cb_size: u32,
    h_wnd: *mut c_void,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: *mut c_void,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: [u8; 16],
    h_balloon_icon: *mut c_void,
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
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[repr(C)]
struct IconInfo {
    f_icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    hbm_mask: *mut c_void,
    hbm_color: *mut c_void,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: *mut c_void,
        h_menu: *mut c_void,
        h_instance: *mut c_void,
        lp_param: *mut c_void,
    ) -> *mut c_void;
    fn DestroyWindow(hwnd: *mut c_void) -> i32;
    fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(lp_msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
    fn TranslateMessage(lp_msg: *const Msg) -> i32;
    fn DispatchMessageW(lp_msg: *const Msg) -> isize;
    fn PostQuitMessage(exit_code: i32);
    fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
    fn RegisterWindowMessageW(lp_string: *const u16) -> u32;
    fn CreatePopupMenu() -> *mut c_void;
    fn AppendMenuW(hmenu: *mut c_void, flags: u32, id_new_item: usize, lp_new_item: *const u16) -> i32;
    fn TrackPopupMenuEx(
        hmenu: *mut c_void,
        fu_flags: u32,
        x: i32,
        y: i32,
        hwnd: *mut c_void,
        lptpm: *const c_void,
    ) -> i32;
    fn DestroyMenu(hmenu: *mut c_void) -> i32;
    fn GetCursorPos(lp_point: *mut Point) -> i32;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    fn CreateIconIndirect(piconinfo: *const IconInfo) -> *mut c_void;
    fn DestroyIcon(hicon: *mut c_void) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(dw_message: u32, lp_data: *const NotifyIconDataW) -> i32;
    fn ShellExecuteW(
        hwnd: *mut c_void,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> isize;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateDIBSection(
        hdc: *mut c_void,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn CreateBitmap(
        n_width: i32,
        n_height: i32,
        n_planes: u32,
        n_bit_count: u32,
        lp_bits: *const c_void,
    ) -> *mut c_void;
    fn DeleteObject(ho: *mut c_void) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        hkey: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegQueryValueExW(
        hkey: isize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        hkey: isize,
        lp_value_name: *const u16,
        reserved: u32,
        dw_type: u32,
        lp_data: *const u8,
        cb_data: u32,
    ) -> i32;
    fn RegDeleteValueW(hkey: isize, lp_value_name: *const u16) -> i32;
    fn RegCloseKey(hkey: isize) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
    fn CreateMutexW(lp_attrs: *const c_void, b_initial_owner: i32, lp_name: *const u16) -> *mut c_void;
    fn GetLastError() -> u32;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide_into<const N: usize>(dst: &mut [u16; N], s: &str) {
    dst.fill(0);
    for (i, ch) in s.encode_utf16().take(N - 1).enumerate() {
        dst[i] = ch;
    }
}

#[derive(Debug, Clone)]
enum WorkerCmd {
    CheckNow,
    ForceCharge(bool),
    SetAutoGuard(bool),
    SetSilentRoutine(bool),
    SetAfkHookEnabled(bool),
    DisplayStateChanged(bool),
    Quit,
}

#[derive(Debug, Clone)]
struct BalloonNotice {
    title: String,
    body: String,
    flags: u32,
}

#[derive(Debug, Clone)]
struct AppSnapshot {
    status: Option<Up6Status>,
    last_error: Option<String>,
    last_checked: String,
    auto_guard: bool,
    in_afk_sleep: bool,
    cfg: Config,
    pending_balloon: Option<BalloonNotice>,
}

struct UiContext {
    snapshot: Arc<Mutex<AppSnapshot>>,
    tx: Sender<WorkerCmd>,
    taskbar_created_msg: u32,
    current_icon: Mutex<usize>, // stores HICON as usize
    power_notify: Mutex<usize>, // stores HPOWERNOTIFY as usize
}

static UI_CTX: OnceLock<UiContext> = OnceLock::new();

#[derive(Clone, Copy)]
enum IconVisual {
    HealthyDischarging(u8),
    Charging(u8),
    Warning(u8),
    Offline,
}

fn create_battery_icon(visual: IconVisual) -> *mut c_void {
    const W: i32 = 32;
    const H: i32 = 32;
    let bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: size_of::<BitmapInfoHeader>() as u32,
            bi_width: W,
            bi_height: -H, // top-down
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0, // BI_RGB
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [0],
    };

    let mut bits_ptr: *mut c_void = null_mut();
    let hbm_color = unsafe { CreateDIBSection(null_mut(), &bmi, 0, &mut bits_ptr, null_mut(), 0) };
    if hbm_color.is_null() || bits_ptr.is_null() {
        return null_mut();
    }

    let pixels = unsafe { std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (W * H) as usize) };
    pixels.fill(0x00000000);

    let argb = |a: u8, r: u8, g: u8, b: u8| -> u32 {
        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    };

    let (border_col, fill_col, fill_pct, draw_bolt, draw_slash) = match visual {
        IconVisual::HealthyDischarging(p) => (argb(255, 230, 245, 235), argb(255, 46, 204, 113), p, false, false),
        IconVisual::Charging(p) => (argb(255, 225, 245, 255), argb(255, 45, 175, 255), p, true, false),
        IconVisual::Warning(p) => (argb(255, 255, 240, 220), argb(255, 245, 158, 11), p, false, false),
        IconVisual::Offline => (argb(255, 160, 165, 175), argb(255, 95, 100, 110), 0, false, true),
    };

    let mut set_px = |x: i32, y: i32, c: u32| {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            pixels[(y * W + x) as usize] = c;
        }
    };

    // Battery cap (top center: x=11..21, y=2..5)
    for y in 2..5 {
        for x in 11..21 {
            set_px(x, y, border_col);
        }
    }

    // Battery body outline (x=6..26, y=5..30, border thickness 2)
    for y in 5..30 {
        for x in 6..26 {
            let is_border = x < 8 || x >= 24 || y < 7 || y >= 28;
            if is_border {
                set_px(x, y, border_col);
            } else {
                set_px(x, y, argb(220, 25, 28, 34));
            }
        }
    }

    // Battery fill (interior x=9..23, y=8..27 => height 19)
    if fill_pct > 0 {
        let filled_h = ((fill_pct.clamp(5, 100) as i32) * 19 + 50) / 100;
        let top_y = (27 - filled_h).clamp(8, 27);
        for y in top_y..27 {
            for x in 9..23 {
                set_px(x, y, fill_col);
            }
        }
    }

    // Lightning bolt when charging
    if draw_bolt {
        let bolt_col = argb(255, 255, 240, 80);
        let bolt_rows: &[(i32, i32, i32)] = &[
            (10, 16, 19),
            (11, 15, 18),
            (12, 14, 18),
            (13, 13, 17),
            (14, 12, 17),
            (15, 11, 19),
            (16, 11, 20),
            (17, 14, 20),
            (18, 15, 19),
            (19, 14, 18),
            (20, 13, 17),
            (21, 13, 16),
            (22, 12, 15),
            (23, 12, 14),
        ];
        for &(y, x0, x1) in bolt_rows {
            for x in x0..=x1 {
                set_px(x, y, bolt_col);
            }
        }
    }

    // Diagonal slash when offline
    if draw_slash {
        let slash_col = argb(255, 235, 90, 90);
        for i in 7..25 {
            set_px(i, i + 1, slash_col);
            set_px(i + 1, i + 1, slash_col);
        }
    }

    let mask_bytes = [0u8; (W * H / 8) as usize];
    let hbm_mask = unsafe { CreateBitmap(W, H, 1, 1, mask_bytes.as_ptr() as *const c_void) };
    let ii = IconInfo {
        f_icon: 1,
        x_hotspot: 0,
        y_hotspot: 0,
        hbm_mask,
        hbm_color,
    };
    let hicon = unsafe { CreateIconIndirect(&ii) };
    unsafe {
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        DeleteObject(hbm_color);
    }
    hicon
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "ShanlingUp6BatteryGuard";

fn is_autostart_enabled() -> bool {
    let subkey = to_wide(RUN_SUBKEY);
    let val_name = to_wide(RUN_VALUE);
    let mut hkey: isize = 0;
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != 0 {
        return false;
    }
    let mut reg_type: u32 = 0;
    let mut size: u32 = 0;
    let exists = unsafe {
        RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut size,
        ) == 0
    };
    unsafe { RegCloseKey(hkey) };
    exists
}

fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    let subkey = to_wide(RUN_SUBKEY);
    let val_name = to_wide(RUN_VALUE);
    let mut hkey: isize = 0;
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) };
    if rc != 0 {
        return Err(format!("RegOpenKeyExW failed: {rc}"));
    }
    let res = if enable {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = format!("\"{}\"", exe.display());
        let wide = to_wide(&cmd);
        let bytes = (wide.len() * 2) as u32;
        let rc2 = unsafe {
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                bytes,
            )
        };
        if rc2 == 0 {
            Ok(())
        } else {
            Err(format!("RegSetValueExW failed: {rc2}"))
        }
    } else {
        let rc2 = unsafe { RegDeleteValueW(hkey, val_name.as_ptr()) };
        if rc2 == 0 || rc2 == 2 {
            Ok(())
        } else {
            Err(format!("RegDeleteValueW failed: {rc2}"))
        }
    };
    unsafe { RegCloseKey(hkey) };
    res
}

fn open_path_in_shell(path: &std::path::Path) {
    let op = to_wide("open");
    let file = to_wide(&path.display().to_string());
    unsafe {
        ShellExecuteW(null_mut(), op.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

fn update_tray_icon(hwnd: *mut c_void, add: bool) {
    let Some(ctx) = UI_CTX.get() else {
        return;
    };
    let (visual, tip, balloon) = {
        let mut snap = ctx.snapshot.lock().unwrap();
        let balloon = snap.pending_balloon.take();
        let visual = match snap.status {
            Some(st) => {
                let pct = st.approx_percent();
                if st.charging {
                    IconVisual::Charging(pct)
                } else if st.voltage_mv > snap.cfg.charge_off_mv || st.voltage_mv < snap.cfg.charge_on_mv {
                    IconVisual::Warning(pct)
                } else {
                    IconVisual::HealthyDischarging(pct)
                }
            }
            None => IconVisual::Offline,
        };
        let mode_str = if snap.in_afk_sleep {
            "AFK休眠中"
        } else if snap.auto_guard {
            "托管中"
        } else {
            "已暂停"
        };
        let tip = match snap.status {
            Some(st) => format!(
                "UP6: {:.3}V (~{}%) | 充电: {}\n状态: {} | 更新: {}",
                st.voltage_mv as f32 / 1000.0,
                st.approx_percent(),
                if st.charging { "开" } else { "关" },
                mode_str,
                snap.last_checked
            ),
            None => format!(
                "UP6: 离线 / 未响应 ({})\n{}",
                mode_str,
                snap.last_error.as_deref().unwrap_or("等待检测...")
            ),
        };
        (visual, tip, balloon)
    };

    let new_icon = create_battery_icon(visual);
    let mut old_icon: *mut c_void = null_mut();
    if let Ok(mut guard) = ctx.current_icon.lock() {
        old_icon = *guard as *mut c_void;
        *guard = new_icon as usize;
    }

    let mut nid: NotifyIconDataW = unsafe { zeroed() };
    nid.cb_size = size_of::<NotifyIconDataW>() as u32;
    nid.h_wnd = hwnd;
    nid.u_id = 1;
    nid.u_callback_message = WM_TRAYICON;
    nid.h_icon = new_icon;
    nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    copy_wide_into(&mut nid.sz_tip, &tip);

    if let Some(notice) = balloon {
        nid.u_flags |= NIF_INFO;
        nid.dw_info_flags = notice.flags;
        copy_wide_into(&mut nid.sz_info_title, &notice.title);
        copy_wide_into(&mut nid.sz_info, &notice.body);
    }

    unsafe {
        Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
        if !old_icon.is_null() {
            DestroyIcon(old_icon);
        }
    }
}

fn remove_tray_icon(hwnd: *mut c_void) {
    let mut nid: NotifyIconDataW = unsafe { zeroed() };
    nid.cb_size = size_of::<NotifyIconDataW>() as u32;
    nid.h_wnd = hwnd;
    nid.u_id = 1;
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
    if let Some(ctx) = UI_CTX.get() {
        if let Ok(mut guard) = ctx.current_icon.lock() {
            let ic = *guard as *mut c_void;
            if !ic.is_null() {
                unsafe { DestroyIcon(ic) };
                *guard = 0;
            }
        }
    }
}

fn show_context_menu(hwnd: *mut c_void) {
    let Some(ctx) = UI_CTX.get() else {
        return;
    };
    let (header1, header2, auto_guard, silent_routine, afk_hook_enabled, has_afk_cmd) = {
        let snap = ctx.snapshot.lock().unwrap();
        let afk_tag = if snap.in_afk_sleep { " [AFK断电中]" } else { "" };
        let h1 = match snap.status {
            Some(st) => format!(
                "UP6: {:.3}V (~{}%) | 充电: {}{}",
                st.voltage_mv as f32 / 1000.0,
                st.approx_percent(),
                if st.charging { "开" } else { "关" },
                afk_tag
            ),
            None => format!("UP6: 离线 / 等待连接{afk_tag}"),
        };
        let h2 = format!(
            "阈值: {:.2}V~{:.2}V | 轮询: {}分(放)/{}分(充)",
            snap.cfg.charge_on_mv as f32 / 1000.0,
            snap.cfg.charge_off_mv as f32 / 1000.0,
            snap.cfg.poll_discharge_secs / 60,
            snap.cfg.poll_charge_secs / 60
        );
        (
            h1,
            h2,
            snap.auto_guard,
            snap.cfg.silent_routine,
            snap.cfg.afk_hook_enabled,
            snap.cfg.afk_sleep_cmd.is_some(),
        )
    };
    let autostart = is_autostart_enabled();

    unsafe {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return;
        }
        let add_item = |flags: u32, id: usize, text: &str| {
            let w = to_wide(text);
            AppendMenuW(hmenu, flags, id, w.as_ptr());
        };

        add_item(MF_STRING | MF_GRAYED | MF_DISABLED, 0, &header1);
        add_item(MF_STRING | MF_GRAYED | MF_DISABLED, 0, &header2);
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        add_item(MF_STRING, IDM_CHECK_NOW, "立即检测 (刷新配置)");
        add_item(
            MF_STRING | if auto_guard { MF_CHECKED } else { 0 },
            IDM_TOGGLE_AUTO,
            "自动控电托管",
        );
        add_item(
            MF_STRING | if silent_routine { MF_CHECKED } else { 0 },
            IDM_TOGGLE_SILENT_ROUTINE,
            "日常切换静默 (仅弹异常告警)",
        );
        let afk_label = if has_afk_cmd {
            "息屏静音外部休眠钩子"
        } else {
            "息屏静音外部休眠钩子 (未配置)"
        };
        add_item(
            MF_STRING | if afk_hook_enabled && has_afk_cmd { MF_CHECKED } else { 0 },
            IDM_TOGGLE_AFK_HOOK,
            afk_label,
        );
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        add_item(MF_STRING, IDM_FORCE_ON, "手动开启充电");
        add_item(MF_STRING, IDM_FORCE_OFF, "手动关闭充电");
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        add_item(
            MF_STRING | if autostart { MF_CHECKED } else { 0 },
            IDM_TOGGLE_AUTOSTART,
            "开机自启动",
        );
        add_item(MF_STRING, IDM_OPEN_CONFIG, "打开配置文件 (config.ini)");
        add_item(MF_STRING, IDM_OPEN_LOG, "查看运行日志 (.log)");
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        add_item(MF_STRING, IDM_EXIT, "退出");

        let mut pt = Point { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenuEx(hmenu, TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, pt.x, pt.y, hwnd, null());
        DestroyMenu(hmenu);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize {
    if let Some(ctx) = UI_CTX.get() {
        if msg == ctx.taskbar_created_msg && msg != 0 {
            update_tray_icon(hwnd, true);
            return 0;
        }
    }

    match msg {
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                show_context_menu(hwnd);
            } else if ev == WM_LBUTTONDBLCLK {
                if let Some(ctx) = UI_CTX.get() {
                    let _ = ctx.tx.send(WorkerCmd::CheckNow);
                }
            }
            0
        }
        WM_POWERBROADCAST => {
            if wparam == PBT_POWERSETTINGCHANGE && lparam != 0 {
                let pbs = &*(lparam as *const PowerBroadcastSetting);
                if pbs.power_setting == GUID_CONSOLE_DISPLAY_STATE && pbs.data_length >= 1 {
                    let state = pbs.data[0];
                    if let Some(ctx) = UI_CTX.get() {
                        if state == 0 {
                            let _ = ctx.tx.send(WorkerCmd::DisplayStateChanged(false));
                        } else if state == 1 {
                            let _ = ctx.tx.send(WorkerCmd::DisplayStateChanged(true));
                        }
                    }
                }
            }
            1
        }
        WM_REFRESH_UI => {
            update_tray_icon(hwnd, false);
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if let Some(ctx) = UI_CTX.get() {
                match id {
                    IDM_CHECK_NOW => {
                        let _ = ctx.tx.send(WorkerCmd::CheckNow);
                    }
                    IDM_TOGGLE_AUTO => {
                        let next = {
                            let snap = ctx.snapshot.lock().unwrap();
                            !snap.auto_guard
                        };
                        let _ = ctx.tx.send(WorkerCmd::SetAutoGuard(next));
                    }
                    IDM_TOGGLE_SILENT_ROUTINE => {
                        let next = {
                            let mut snap = ctx.snapshot.lock().unwrap();
                            snap.cfg.silent_routine = !snap.cfg.silent_routine;
                            snap.cfg.silent_routine
                        };
                        if let Err(e) = Config::persist_bool_setting(&Config::config_path(), "silent_routine", next) {
                            append_log(&format!("保存 silent_routine 失败: {e}"));
                        }
                        let _ = ctx.tx.send(WorkerCmd::SetSilentRoutine(next));
                    }
                    IDM_TOGGLE_AFK_HOOK => {
                        let next = {
                            let mut snap = ctx.snapshot.lock().unwrap();
                            snap.cfg.afk_hook_enabled = !snap.cfg.afk_hook_enabled;
                            snap.cfg.afk_hook_enabled
                        };
                        if let Err(e) = Config::persist_bool_setting(&Config::config_path(), "afk_hook_enabled", next) {
                            append_log(&format!("保存 afk_hook_enabled 失败: {e}"));
                        }
                        let _ = ctx.tx.send(WorkerCmd::SetAfkHookEnabled(next));
                    }
                    IDM_FORCE_ON => {
                        let _ = ctx.tx.send(WorkerCmd::ForceCharge(true));
                    }
                    IDM_FORCE_OFF => {
                        let _ = ctx.tx.send(WorkerCmd::ForceCharge(false));
                    }
                    IDM_TOGGLE_AUTOSTART => {
                        let target = !is_autostart_enabled();
                        if let Err(e) = set_autostart_enabled(target) {
                            append_log(&format!("切换开机自启失败: {e}"));
                        } else {
                            append_log(&format!("开机自启已{}", if target { "开启" } else { "关闭" }));
                        }
                    }
                    IDM_OPEN_CONFIG => {
                        let p = Config::config_path();
                        if !p.exists() {
                            let _ = Config::default().write_template(&p);
                        }
                        open_path_in_shell(&p);
                    }
                    IDM_OPEN_LOG => {
                        let p = Config::log_path();
                        if !p.exists() {
                            append_log("日志已创建");
                        }
                        open_path_in_shell(&p);
                    }
                    IDM_EXIT => {
                        let _ = ctx.tx.send(WorkerCmd::Quit);
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_ENDSESSION => {
            remove_tray_icon(hwnd);
            0
        }
        WM_DESTROY => {
            if let Some(ctx) = UI_CTX.get() {
                if let Ok(mut guard) = ctx.power_notify.lock() {
                    let h = *guard as *mut c_void;
                    if !h.is_null() {
                        power::UnregisterPowerSettingNotification(h);
                        *guard = 0;
                    }
                }
            }
            remove_tray_icon(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[derive(Default)]
struct AlertTracker {
    ever_online: bool,
    consecutive_failures: u32,
    offline_alerted: bool,
    low_voltage_alerted: bool,
}

fn worker_loop(hwnd_raw: usize, snapshot: Arc<Mutex<AppSnapshot>>, rx: Receiver<WorkerCmd>) {
    let mut cfg = Config::load_or_create();
    let mut auto_guard = cfg.auto_guard;
    let mut cached_addr: Option<u64> = None;
    let mut charging_history: Vec<u16> = Vec::new();
    let mut alerts = AlertTracker::default();
    let mut display_on = true;
    let mut in_afk_sleep = false;
    let mut audio_playing_logged = false;
    let mut afk_check_deadline: Option<Instant> = None;

    append_log(&format!(
        "UP6 Battery Guard 启动 | 阈值={}..{}mV | 平台兜底={}次(Δ<={}mV) | 轮询=放电{}s/充电{}s | 自动托管={} | 日常静默={} | AFK钩子={}",
        cfg.charge_on_mv,
        cfg.charge_off_mv,
        cfg.charge_stall_polls,
        cfg.charge_stall_delta_mv,
        cfg.poll_discharge_secs,
        cfg.poll_charge_secs,
        auto_guard,
        cfg.silent_routine,
        if cfg.afk_hook_enabled && cfg.afk_sleep_cmd.is_some() { "已配置" } else { "未启用" }
    ));

    let run_check = |cfg: &Config,
                     auto_guard: bool,
                     force: Option<bool>,
                     cached_addr: &mut Option<u64>,
                     charging_history: &mut Vec<u16>,
                     alerts: &mut AlertTracker|
     -> (Result<Up6Status, String>, Option<BalloonNotice>) {
        let addr = match *cached_addr {
            Some(a) => a,
            None => match resolve_target_addr(cfg.mac.as_deref()) {
                Ok((name, a)) => {
                    append_log(&format!("锁定设备: {name} ({:012X})", a));
                    *cached_addr = Some(a);
                    a
                }
                Err(e) => return (Err(e), None),
            },
        };

        let mut sess = match GaiaSession::connect(addr, 3000) {
            Ok(s) => s,
            Err(e) => {
                // If auto-detected MAC failed, clear cache so next attempt re-checks paired devices
                if cfg.mac.is_none() {
                    *cached_addr = None;
                }
                return (Err(e), None);
            }
        };

        let mut balloon: Option<BalloonNotice> = None;
        let final_status = if let Some(target_on) = force {
            charging_history.clear();
            match sess.set_charging(target_on) {
                Ok(st) => {
                    append_log(&format!(
                        "手动设置充电 -> {} | 验证: {} ({} mV)",
                        if target_on { "ON" } else { "OFF" },
                        if st.charging { "ON" } else { "OFF" },
                        st.voltage_mv
                    ));
                    if st.charging != target_on {
                        if cfg.notify {
                            balloon = Some(BalloonNotice {
                                title: "Shanling UP6 控电验证异常".to_string(),
                                body: format!(
                                    "请求充电={}，但回读仍为={} ({:.3}V)",
                                    if target_on { "开" } else { "关" },
                                    if st.charging { "开" } else { "关" },
                                    st.voltage_mv as f32 / 1000.0
                                ),
                                flags: NIIF_ERROR,
                            });
                        }
                    } else if cfg.notify && !cfg.silent_routine {
                        balloon = Some(BalloonNotice {
                            title: "Shanling UP6 手动控电".to_string(),
                            body: format!(
                                "已{}充电 | 当前电压: {:.3}V",
                                if st.charging { "开启" } else { "关闭" },
                                st.voltage_mv as f32 / 1000.0
                            ),
                            flags: NIIF_INFO,
                        });
                    }
                    Ok(st)
                }
                Err(e) => {
                    if cfg.notify {
                        balloon = Some(BalloonNotice {
                            title: "Shanling UP6 控电指令失败".to_string(),
                            body: e.clone(),
                            flags: NIIF_ERROR,
                        });
                    }
                    Err(e)
                }
            }
        } else {
            match sess.query_status() {
                Ok(st) => {
                    if st.charging {
                        charging_history.push(st.voltage_mv);
                        if charging_history.len() > 16 {
                            charging_history.remove(0);
                        }
                    } else {
                        charging_history.clear();
                    }

                    if auto_guard {
                        let threshold_action = cfg.decide_charging(st.voltage_mv, st.charging);
                        let plateau_cutoff = threshold_action.is_none()
                            && st.charging
                            && cfg.is_charge_plateau(charging_history);

                        if let Some(target_on) = threshold_action {
                            charging_history.clear();
                            match sess.set_charging(target_on) {
                                Ok(new_st) => {
                                    append_log(&format!(
                                        "自动控电触发: {}mV -> 充电 {} (验证={})",
                                        new_st.voltage_mv,
                                        if target_on { "ON" } else { "OFF" },
                                        if new_st.charging { "ON" } else { "OFF" }
                                    ));
                                    if new_st.charging != target_on {
                                        if cfg.notify {
                                            balloon = Some(BalloonNotice {
                                                title: "Shanling UP6 控电验证异常".to_string(),
                                                body: format!(
                                                    "自动切换充电={} 失败，回读仍为={} ({:.3}V)",
                                                    if target_on { "开" } else { "关" },
                                                    if new_st.charging { "开" } else { "关" },
                                                    new_st.voltage_mv as f32 / 1000.0
                                                ),
                                                flags: NIIF_ERROR,
                                            });
                                        }
                                    } else if cfg.notify && !cfg.silent_routine {
                                        balloon = Some(BalloonNotice {
                                            title: "Shanling UP6 电池保护".to_string(),
                                            body: format!(
                                                "电压 {:.3}V，已自动{}充电",
                                                new_st.voltage_mv as f32 / 1000.0,
                                                if new_st.charging { "开启" } else { "关闭" }
                                            ),
                                            flags: NIIF_INFO,
                                        });
                                    }
                                    Ok(new_st)
                                }
                                Err(e) => {
                                    if cfg.notify {
                                        balloon = Some(BalloonNotice {
                                            title: "Shanling UP6 自动控电失败".to_string(),
                                            body: e.clone(),
                                            flags: NIIF_ERROR,
                                        });
                                    }
                                    Err(e)
                                }
                            }
                        } else if plateau_cutoff {
                            let recent = charging_history
                                .iter()
                                .rev()
                                .take(cfg.charge_stall_polls)
                                .rev()
                                .copied()
                                .collect::<Vec<_>>();
                            charging_history.clear();
                            match sess.set_charging(false) {
                                Ok(new_st) => {
                                    append_log(&format!(
                                        "恒压平台兜底触发: 连续{}次停涨 {:?}mV -> 充电 OFF (验证={}, {}mV)",
                                        cfg.charge_stall_polls,
                                        recent,
                                        if new_st.charging { "ON" } else { "OFF" },
                                        new_st.voltage_mv
                                    ));
                                    // Always alert on CV plateau fallback (indicates ceiling below charge_off_mv)
                                    if cfg.notify {
                                        balloon = Some(BalloonNotice {
                                            title: "Shanling UP6 恒压平台告警".to_string(),
                                            body: format!(
                                                "电压已在 {:.3}V 平台期停涨，已触发兜底断充（建议下调 charge_off_mv）",
                                                new_st.voltage_mv as f32 / 1000.0
                                            ),
                                            flags: NIIF_WARNING,
                                        });
                                    }
                                    Ok(new_st)
                                }
                                Err(e) => {
                                    if cfg.notify {
                                        balloon = Some(BalloonNotice {
                                            title: "Shanling UP6 兜底断充失败".to_string(),
                                            body: e.clone(),
                                            flags: NIIF_ERROR,
                                        });
                                    }
                                    Err(e)
                                }
                            }
                        } else {
                            append_log(&format!(
                                "巡检正常: {}mV (~{}%) | 充电={}",
                                st.voltage_mv,
                                st.approx_percent(),
                                if st.charging { "ON" } else { "OFF" }
                            ));
                            Ok(st)
                        }
                    } else {
                        append_log(&format!(
                            "巡检(托管已暂停): {}mV | 充电={}",
                            st.voltage_mv,
                            if st.charging { "ON" } else { "OFF" }
                        ));
                        Ok(st)
                    }
                }
                Err(e) => Err(e),
            }
        };

        // Post-check anomaly alerts (critical low voltage)
        if let Ok(st) = final_status {
            let crit_low_mv = cfg.charge_on_mv.saturating_sub(120).min(3580);
            if st.voltage_mv <= crit_low_mv {
                if !alerts.low_voltage_alerted && cfg.notify && balloon.is_none() {
                    alerts.low_voltage_alerted = true;
                    balloon = Some(BalloonNotice {
                        title: "Shanling UP6 电量过低告警".to_string(),
                        body: format!(
                            "当前电压仅 {:.3}V（充电={}），请检查 USB 供电是否充足",
                            st.voltage_mv as f32 / 1000.0,
                            if st.charging { "开" } else { "关" }
                        ),
                        flags: NIIF_WARNING,
                    });
                }
            } else if st.voltage_mv > cfg.charge_on_mv {
                alerts.low_voltage_alerted = false;
            }
        }

        (final_status, balloon)
    };

    let try_enter_afk_sleep = |cfg: &Config,
                               in_afk_sleep: &mut bool,
                               audio_playing_logged: &mut bool,
                               afk_check_deadline: &mut Option<Instant>|
     -> Option<BalloonNotice> {
        let Some(cmd) = cfg.afk_sleep_cmd.as_deref() else {
            *afk_check_deadline = None;
            return None;
        };
        if *in_afk_sleep || !cfg.afk_hook_enabled {
            *afk_check_deadline = None;
            return None;
        }
        match power::is_audio_playing() {
            Ok((true, peak)) => {
                if !*audio_playing_logged {
                    append_log(&format!(
                        "显示器已休眠但检测到音频正在播放 (peak={peak:.4})，暂不执行休眠钩子，{}s 后复检",
                        cfg.afk_audio_check_secs
                    ));
                    *audio_playing_logged = true;
                }
                *afk_check_deadline = Some(Instant::now() + Duration::from_secs(cfg.afk_audio_check_secs));
                return None;
            }
            Err(e) => {
                append_log(&format!("音频活跃检测失败，暂不执行休眠钩子: {e}"));
                *afk_check_deadline = Some(Instant::now() + Duration::from_secs(cfg.afk_audio_check_secs));
                return None;
            }
            Ok((false, _)) => {}
        }

        // Confirmed: display OFF + no audio playing => run external AFK sleep hook
        *afk_check_deadline = None;
        *audio_playing_logged = false;

        match power::run_hook_command(cmd) {
            Ok(()) => {
                *in_afk_sleep = true;
                append_log(&format!("显示器休眠且静音：已执行外部休眠钩子: {cmd}"));
                None
            }
            Err(e) => {
                append_log(&format!("AFK 外部休眠钩子执行失败: {e}"));
                if cfg.notify {
                    Some(BalloonNotice {
                        title: "Shanling UP6 AFK 钩子失败".to_string(),
                        body: e,
                        flags: NIIF_WARNING,
                    })
                } else {
                    None
                }
            }
        }
    };

    let wake_from_afk = |cfg: &Config, in_afk_sleep: &mut bool| -> Option<BalloonNotice> {
        if !*in_afk_sleep {
            return None;
        }
        *in_afk_sleep = false;
        if let Some(cmd) = cfg.afk_wake_cmd.as_deref() {
            match power::run_hook_command(cmd) {
                Ok(()) => {
                    append_log(&format!("显示器唤醒：已执行外部唤醒钩子: {cmd}"));
                    None
                }
                Err(e) => {
                    append_log(&format!("显示器唤醒外部钩子执行失败: {e}"));
                    if cfg.notify {
                        Some(BalloonNotice {
                            title: "Shanling UP6 唤醒钩子失败".to_string(),
                            body: e,
                            flags: NIIF_ERROR,
                        })
                    } else {
                        None
                    }
                }
            }
        } else {
            None
        }
    };

    let mut next_force: Option<bool> = None;
    loop {
        let (res, mut balloon) = run_check(
            &cfg,
            auto_guard,
            next_force.take(),
            &mut cached_addr,
            &mut charging_history,
            &mut alerts,
        );
        let next_wait_secs = match &res {
            Ok(st) => {
                alerts.ever_online = true;
                alerts.consecutive_failures = 0;
                alerts.offline_alerted = false;
                if st.charging {
                    cfg.poll_charge_secs
                } else {
                    cfg.poll_discharge_secs
                }
            }
            Err(e) => {
                append_log(&format!("巡检失败: {e}"));
                alerts.consecutive_failures = alerts.consecutive_failures.saturating_add(1);
                if alerts.ever_online
                    && alerts.consecutive_failures >= 2
                    && !alerts.offline_alerted
                    && cfg.notify
                    && balloon.is_none()
                {
                    alerts.offline_alerted = true;
                    balloon = Some(BalloonNotice {
                        title: "Shanling UP6 连接异常".to_string(),
                        body: format!("连续 {} 次巡检失败：{e}", alerts.consecutive_failures),
                        flags: NIIF_WARNING,
                    });
                }
                cfg.poll_offline_secs
            }
        };

        {
            let mut snap = snapshot.lock().unwrap();
            snap.cfg = cfg.clone();
            snap.auto_guard = auto_guard;
            snap.in_afk_sleep = in_afk_sleep;
            snap.last_checked = local_timestamp_string()
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .to_string();
            match res {
                Ok(st) => {
                    snap.status = Some(st);
                    snap.last_error = None;
                }
                Err(e) => {
                    snap.status = None;
                    snap.last_error = Some(e);
                }
            }
            if balloon.is_some() {
                snap.pending_balloon = balloon;
            }
        }
        unsafe {
            PostMessageW(hwnd_raw as *mut c_void, WM_REFRESH_UI, 0, 0);
        }

        // Wait until next scheduled battery poll, AFK audio check, or user command
        let poll_deadline = Instant::now() + Duration::from_secs(next_wait_secs);
        loop {
            let now = Instant::now();
            let next_target = match afk_check_deadline {
                Some(ad) if ad < poll_deadline => ad,
                _ => poll_deadline,
            };
            let remaining = next_target.saturating_duration_since(now);
            if remaining.is_zero() {
                if afk_check_deadline.map(|ad| ad <= now).unwrap_or(false) {
                    let afk_notice = try_enter_afk_sleep(
                        &cfg,
                        &mut in_afk_sleep,
                        &mut audio_playing_logged,
                        &mut afk_check_deadline,
                    );
                    {
                        let mut snap = snapshot.lock().unwrap();
                        snap.in_afk_sleep = in_afk_sleep;
                        if afk_notice.is_some() {
                            snap.pending_balloon = afk_notice;
                        }
                    }
                    unsafe {
                        PostMessageW(hwnd_raw as *mut c_void, WM_REFRESH_UI, 0, 0);
                    }
                    continue;
                }
                break;
            }
            match rx.recv_timeout(remaining) {
                Ok(WorkerCmd::CheckNow) => {
                    cfg = Config::load_or_create();
                    cached_addr = None;
                    break;
                }
                Ok(WorkerCmd::ForceCharge(on)) => {
                    next_force = Some(on);
                    break;
                }
                Ok(WorkerCmd::SetAutoGuard(en)) => {
                    auto_guard = en;
                    append_log(&format!("自动控电托管: {}", if en { "已开启" } else { "已暂停" }));
                    {
                        let mut snap = snapshot.lock().unwrap();
                        snap.auto_guard = en;
                    }
                    unsafe {
                        PostMessageW(hwnd_raw as *mut c_void, WM_REFRESH_UI, 0, 0);
                    }
                    if en {
                        break;
                    }
                }
                Ok(WorkerCmd::SetSilentRoutine(silent)) => {
                    cfg.silent_routine = silent;
                    append_log(&format!(
                        "日常切换通知: {}",
                        if silent { "静默(仅弹异常告警)" } else { "全部通知" }
                    ));
                }
                Ok(WorkerCmd::SetAfkHookEnabled(enabled)) => {
                    cfg.afk_hook_enabled = enabled;
                    append_log(&format!(
                        "息屏静音外部休眠钩子: {}",
                        if enabled { "已开启" } else { "已关闭" }
                    ));
                    if !enabled && in_afk_sleep {
                        let n = wake_from_afk(&cfg, &mut in_afk_sleep);
                        {
                            let mut snap = snapshot.lock().unwrap();
                            snap.in_afk_sleep = in_afk_sleep;
                            if n.is_some() {
                                snap.pending_balloon = n;
                            }
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as *mut c_void, WM_REFRESH_UI, 0, 0);
                        }
                    }
                }
                Ok(WorkerCmd::DisplayStateChanged(is_on)) => {
                    if is_on == display_on {
                        continue;
                    }
                    display_on = is_on;
                    if !is_on {
                        audio_playing_logged = false;
                        if cfg.afk_hook_enabled && cfg.afk_sleep_cmd.is_some() && !in_afk_sleep {
                            append_log(&format!(
                                "检测到显示器已关闭，{}s 后检查音频并决定是否执行休眠钩子",
                                cfg.afk_silence_delay_secs
                            ));
                            afk_check_deadline =
                                Some(Instant::now() + Duration::from_secs(cfg.afk_silence_delay_secs));
                        }
                    } else {
                        afk_check_deadline = None;
                        audio_playing_logged = false;
                        if in_afk_sleep {
                            let wake_notice = wake_from_afk(&cfg, &mut in_afk_sleep);
                            {
                                let mut snap = snapshot.lock().unwrap();
                                snap.in_afk_sleep = in_afk_sleep;
                                if wake_notice.is_some() {
                                    snap.pending_balloon = wake_notice;
                                }
                            }
                            unsafe {
                                PostMessageW(hwnd_raw as *mut c_void, WM_REFRESH_UI, 0, 0);
                            }
                        }
                    }
                }
                Ok(WorkerCmd::Quit) | Err(RecvTimeoutError::Disconnected) => {
                    if in_afk_sleep {
                        let _ = wake_from_afk(&cfg, &mut in_afk_sleep);
                    }
                    append_log("UP6 Battery Guard 退出");
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

pub fn run_tray_app() -> Result<(), String> {
    // Prevent duplicate tray instances
    let mutex_name = to_wide("Local\\ShanlingUp6BatteryGuardMutex");
    let hmutex = unsafe { CreateMutexW(null(), 0, mutex_name.as_ptr()) };
    if hmutex.is_null() {
        return Err("CreateMutexW failed".to_string());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Ok(());
    }

    let cfg = Config::load_or_create();
    let hinst = unsafe { GetModuleHandleW(null()) };
    let class_name = to_wide("ShanlingUp6BatteryGuardWndClass");
    let win_title = to_wide("Shanling UP6 Battery Guard");
    let taskbar_msg_name = to_wide("TaskbarCreated");
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };

    let wc = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        style: 0,
        lpfn_wnd_proc: Some(wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: hinst,
        h_icon: null_mut(),
        h_cursor: null_mut(),
        hbr_background: null_mut(),
        lpsz_menu_name: null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: null_mut(),
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err("RegisterClassExW failed".to_string());
    }

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            win_title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return Err("CreateWindowExW failed".to_string());
    }

    let snapshot = Arc::new(Mutex::new(AppSnapshot {
        status: None,
        last_error: Some("初始化检测中...".to_string()),
        last_checked: "--:--:--".to_string(),
        auto_guard: cfg.auto_guard,
        in_afk_sleep: false,
        cfg,
        pending_balloon: None,
    }));

    let h_power = unsafe {
        power::RegisterPowerSettingNotification(
            hwnd,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    };

    let (tx, rx) = mpsc::channel();
    let _ = UI_CTX.set(UiContext {
        snapshot: Arc::clone(&snapshot),
        tx,
        taskbar_created_msg,
        current_icon: Mutex::new(0),
        power_notify: Mutex::new(h_power as usize),
    });

    update_tray_icon(hwnd, true);

    let hwnd_raw = hwnd as usize;
    let worker_handle = std::thread::spawn(move || {
        worker_loop(hwnd_raw, snapshot, rx);
    });

    unsafe {
        let mut msg: Msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let _ = worker_handle.join();
    Ok(())
}
