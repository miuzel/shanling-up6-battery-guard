use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr::null_mut;
use std::thread;
use std::time::Duration;

// ---- Display Power Setting Notification ----
// GUID_CONSOLE_DISPLAY_STATE = {6FE69556-704A-47A0-8F24-C28D936FDA47}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WinGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

pub const GUID_CONSOLE_DISPLAY_STATE: WinGuid = WinGuid {
    data1: 0x6FE69556,
    data2: 0x704A,
    data3: 0x47A0,
    data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
};

#[repr(C)]
pub struct PowerBroadcastSetting {
    pub power_setting: WinGuid,
    pub data_length: u32,
    pub data: [u8; 1],
}

pub const WM_POWERBROADCAST: u32 = 0x0218;
pub const PBT_POWERSETTINGCHANGE: usize = 0x8013;
pub const DEVICE_NOTIFY_WINDOW_HANDLE: u32 = 0x00000000;

#[link(name = "user32")]
extern "system" {
    pub fn RegisterPowerSettingNotification(
        h_recipient: *mut c_void,
        power_setting_guid: *const WinGuid,
        flags: u32,
    ) -> *mut c_void;
    pub fn UnregisterPowerSettingNotification(handle: *mut c_void) -> i32;
}

// ---- WASAPI Audio Activity Detection (zero-crate COM FFI) ----
const COINIT_MULTITHREADED: u32 = 0x0;
const CLSCTX_ALL: u32 = 0x17;
const E_RENDER: u32 = 0;
const DEVICE_STATE_ACTIVE: u32 = 0x00000001;

// CLSID_MMDeviceEnumerator = {BCDE0395-E52F-467C-8E3D-C4579291692E}
const CLSID_MMDEVICE_ENUMERATOR: WinGuid = WinGuid {
    data1: 0xBCDE0395,
    data2: 0xE52F,
    data3: 0x467C,
    data4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
};

// IID_IMMDeviceEnumerator = {A95664D2-9614-4F35-A746-DE8DB63617E6}
const IID_IMMDEVICE_ENUMERATOR: WinGuid = WinGuid {
    data1: 0xA95664D2,
    data2: 0x9614,
    data3: 0x4F35,
    data4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
};

// IID_IAudioMeterInformation = {C02216F6-8C67-4B5B-9D00-D008E73E0064}
const IID_IAUDIO_METER_INFORMATION: WinGuid = WinGuid {
    data1: 0xC02216F6,
    data2: 0x8C67,
    data3: 0x4B5B,
    data4: [0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64],
};

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        rclsid: *const WinGuid,
        p_unk_outer: *mut c_void,
        dw_cls_context: u32,
        riid: *const WinGuid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

#[repr(C)]
struct ComObject {
    vtable: *const *const c_void,
}

unsafe fn com_release(obj: *mut c_void) {
    if obj.is_null() {
        return;
    }
    let vt = (*(obj as *const ComObject)).vtable;
    let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
    release(obj);
}

/// Sample peak audio output level across all active Windows render endpoints.
/// Takes `samples` readings spaced by `interval_ms` and returns the maximum peak (0.0..=1.0).
pub fn sample_render_audio_peak(samples: usize, interval_ms: u64) -> Result<f32, String> {
    unsafe {
        let hr_init = CoInitializeEx(null_mut(), COINIT_MULTITHREADED);
        let should_uninit = hr_init == 0 || hr_init == 1;
        if hr_init < 0 && hr_init != -2147417850 {
            return Err(format!("CoInitializeEx failed: 0x{:08X}", hr_init as u32));
        }

        let res = sample_render_audio_peak_inner(samples.max(1), interval_ms);
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

unsafe fn sample_render_audio_peak_inner(samples: usize, interval_ms: u64) -> Result<f32, String> {
    let mut enumerator: *mut c_void = null_mut();
    let hr = CoCreateInstance(
        &CLSID_MMDEVICE_ENUMERATOR,
        null_mut(),
        CLSCTX_ALL,
        &IID_IMMDEVICE_ENUMERATOR,
        &mut enumerator,
    );
    if hr < 0 || enumerator.is_null() {
        return Err(format!("CoCreateInstance(MMDeviceEnumerator) failed: 0x{:08X}", hr as u32));
    }

    let enum_vt = (*(enumerator as *const ComObject)).vtable;
    let enum_endpoints: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32 =
        std::mem::transmute(*enum_vt.add(3));

    let mut collection: *mut c_void = null_mut();
    let hr2 = enum_endpoints(enumerator, E_RENDER, DEVICE_STATE_ACTIVE, &mut collection);
    com_release(enumerator);
    if hr2 < 0 || collection.is_null() {
        return Err(format!("EnumAudioEndpoints failed: 0x{:08X}", hr2 as u32));
    }

    let col_vt = (*(collection as *const ComObject)).vtable;
    let get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
        std::mem::transmute(*col_vt.add(3));
    let get_item: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
        std::mem::transmute(*col_vt.add(4));

    let mut count: u32 = 0;
    if get_count(collection, &mut count) < 0 {
        com_release(collection);
        return Err("IMMDeviceCollection::GetCount failed".to_string());
    }

    let mut meters: Vec<*mut c_void> = Vec::new();
    for idx in 0..count {
        let mut dev: *mut c_void = null_mut();
        if get_item(collection, idx, &mut dev) >= 0 && !dev.is_null() {
            let dev_vt = (*(dev as *const ComObject)).vtable;
            let activate: unsafe extern "system" fn(
                *mut c_void,
                *const WinGuid,
                u32,
                *mut c_void,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(*dev_vt.add(3));
            let mut meter: *mut c_void = null_mut();
            if activate(dev, &IID_IAUDIO_METER_INFORMATION, CLSCTX_ALL, null_mut(), &mut meter) >= 0
                && !meter.is_null()
            {
                meters.push(meter);
            }
            com_release(dev);
        }
    }
    com_release(collection);

    let mut max_peak: f32 = 0.0;
    for s in 0..samples {
        for &meter in &meters {
            let m_vt = (*(meter as *const ComObject)).vtable;
            let get_peak: unsafe extern "system" fn(*mut c_void, *mut f32) -> i32 =
                std::mem::transmute(*m_vt.add(3));
            let mut peak: f32 = 0.0;
            if get_peak(meter, &mut peak) >= 0 && peak > max_peak {
                max_peak = peak;
            }
        }
        if s + 1 < samples && interval_ms > 0 {
            thread::sleep(Duration::from_millis(interval_ms));
        }
    }

    for meter in meters {
        com_release(meter);
    }

    Ok(max_peak)
}

/// Returns true if any active render audio endpoint is currently outputting audible signal.
pub fn is_audio_playing() -> Result<(bool, f32), String> {
    let peak = sample_render_audio_peak(3, 120)?;
    Ok((peak > 0.0005, peak))
}

const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Run an optional external AFK hook command (e.g. `uhubctl` for a PPPS USB hub that cuts 5V VBUS
/// so UP6 Car Mode powers off to 0 mA on sleep and powers back on upon display wake).
pub fn run_hook_command(cmd_line: &str) -> Result<(), String> {
    let trimmed = cmd_line.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let output = Command::new("cmd.exe")
        .args(["/C", trimmed])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("执行外部命令失败: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let code = output.status.code().unwrap_or(-1);
        Err(format!("命令退出码 {code}: {stderr}"))
    }
}
