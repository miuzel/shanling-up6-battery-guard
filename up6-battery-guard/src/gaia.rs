use std::ffi::c_void;
use std::mem::{size_of, zeroed};

const AF_BTH: i32 = 32;
const SOCK_STREAM: i32 = 1;
const BTHPROTO_RFCOMM: i32 = 3;
const INVALID_SOCKET: usize = !0usize;
const SOL_SOCKET: i32 = 0xFFFF;
const SO_SNDTIMEO: i32 = 0x1005;
const SO_RCVTIMEO: i32 = 0x1006;

pub const GAIA_VENDOR_ID: u16 = 0x000A;
pub const CMD_GET_API_VERSION: u16 = 0x0300;
pub const CMD_GET_BATTERY_LEVEL: u16 = 0x0302;
pub const CMD_GET_CHARGING_SWITCH: u16 = 0x0284;
pub const CMD_SET_CHARGING_SWITCH: u16 = 0x0204;
const CMD_ACK_MASK: u16 = 0x8000;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

// 00001101-0000-1000-8000-00805f9b34fb (Standard SPP - verified active on Shanling UP6)
const UUID_SPP: Guid = Guid {
    data1: 0x00001101,
    data2: 0x0000,
    data3: 0x1000,
    data4: [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB],
};

// 00001107-d102-11e1-9b23-00025b00a5a5 (Qualcomm GAIA RFCOMM fallback)
const UUID_GAIA: Guid = Guid {
    data1: 0x00001107,
    data2: 0xD102,
    data3: 0x11E1,
    data4: [0x9B, 0x23, 0x00, 0x02, 0x5B, 0x00, 0xA5, 0xA5],
};

#[repr(C, packed)]
struct SockAddrBth {
    address_family: u16,
    bt_addr: u64,
    service_class_id: Guid,
    port: u32,
}

#[repr(C)]
struct WsaData {
    version: u16,
    high_version: u16,
    max_sockets: u16,
    max_udp_dg: u16,
    vendor_info: *mut u8,
    description: [u8; 257],
    system_status: [u8; 129],
}

#[repr(C)]
struct BluetoothDeviceSearchParams {
    dw_size: u32,
    f_return_authenticated: i32,
    f_return_remembered: i32,
    f_return_unknown: i32,
    f_return_connected: i32,
    f_issue_inquiry: i32,
    c_timeout_multiplier: u8,
    h_radio: *mut c_void,
}

#[repr(C)]
struct BluetoothDeviceInfo {
    dw_size: u32,
    address: u64,
    ul_class_of_device: u32,
    f_connected: i32,
    f_remembered: i32,
    f_authenticated: i32,
    st_last_seen: [u16; 8],
    st_last_used: [u16; 8],
    sz_name: [u16; 248],
}

#[link(name = "ws2_32")]
extern "system" {
    fn WSAStartup(w_version_requested: u16, lp_wsa_data: *mut WsaData) -> i32;
    fn WSACleanup() -> i32;
    fn WSAGetLastError() -> i32;
    fn socket(af: i32, sock_type: i32, protocol: i32) -> usize;
    fn connect(s: usize, name: *const c_void, namelen: i32) -> i32;
    fn send(s: usize, buf: *const u8, len: i32, flags: i32) -> i32;
    fn recv(s: usize, buf: *mut u8, len: i32, flags: i32) -> i32;
    fn setsockopt(s: usize, level: i32, optname: i32, optval: *const c_void, optlen: i32) -> i32;
    fn closesocket(s: usize) -> i32;
}

extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
}

type FnBtFindFirst =
    unsafe extern "system" fn(*const BluetoothDeviceSearchParams, *mut BluetoothDeviceInfo) -> *mut c_void;
type FnBtFindNext = unsafe extern "system" fn(*mut c_void, *mut BluetoothDeviceInfo) -> i32;
type FnBtFindClose = unsafe extern "system" fn(*mut c_void) -> i32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Up6Status {
    pub voltage_mv: u16,
    pub charging: bool,
    pub api_version: (u8, u8, u8),
}

impl Up6Status {
    /// Approximate percentage for display only (hysteresis control uses exact mV).
    /// Calibrated against real Shanling UP6 USB-DAC discharge/charge curve
    /// (CV plateau ~4040 mV under USB-DAC load, ~4150-4195 mV idle/BT).
    pub fn approx_percent(&self) -> u8 {
        const POINTS: &[(u16, u16)] = &[
            (3400, 0),
            (3600, 15),
            (3720, 30),
            (3820, 50),
            (3920, 70),
            (3980, 82),
            (4040, 95),
            (4140, 100),
        ];
        let v = self.voltage_mv;
        if v <= POINTS[0].0 {
            return 0;
        }
        for w in POINTS.windows(2) {
            let (v0, p0) = w[0];
            let (v1, p1) = w[1];
            if v <= v1 {
                let num = (v - v0) as u32 * (p1 - p0) as u32;
                let den = (v1 - v0) as u32;
                return (p0 as u32 + (num + den / 2) / den) as u8;
            }
        }
        100
    }
}

pub fn parse_mac(mac_str: &str) -> Result<u64, String> {
    let hex: String = mac_str
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if hex.len() != 12 {
        return Err(format!("Invalid Bluetooth MAC address: {mac_str:?}"));
    }
    u64::from_str_radix(&hex, 16).map_err(|e| format!("Invalid MAC {mac_str:?}: {e}"))
}

pub fn format_mac(addr: u64) -> String {
    let b = addr.to_be_bytes();
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        b[2], b[3], b[4], b[5], b[6], b[7]
    )
}

pub fn find_paired_up6() -> Result<(String, u64), String> {
    let dll_name: Vec<u16> = "BluetoothApis.dll\0".encode_utf16().collect();
    let hmod = unsafe { LoadLibraryW(dll_name.as_ptr()) };
    if hmod.is_null() {
        return Err("Failed to load BluetoothApis.dll".to_string());
    }

    let result = unsafe {
        let p_first = GetProcAddress(hmod, b"BluetoothFindFirstDevice\0".as_ptr());
        let p_next = GetProcAddress(hmod, b"BluetoothFindNextDevice\0".as_ptr());
        let p_close = GetProcAddress(hmod, b"BluetoothFindDeviceClose\0".as_ptr());
        if p_first.is_null() || p_next.is_null() || p_close.is_null() {
            Err("BluetoothApis.dll missing required exports".to_string())
        } else {
            let find_first: FnBtFindFirst = std::mem::transmute(p_first);
            let find_next: FnBtFindNext = std::mem::transmute(p_next);
            let find_close: FnBtFindClose = std::mem::transmute(p_close);

            let params = BluetoothDeviceSearchParams {
                dw_size: size_of::<BluetoothDeviceSearchParams>() as u32,
                f_return_authenticated: 1,
                f_return_remembered: 1,
                f_return_unknown: 0,
                f_return_connected: 1,
                f_issue_inquiry: 0,
                c_timeout_multiplier: 0,
                h_radio: std::ptr::null_mut(),
            };
            let mut info: BluetoothDeviceInfo = zeroed();
            info.dw_size = size_of::<BluetoothDeviceInfo>() as u32;

            let handle = find_first(&params, &mut info);
            if handle.is_null() {
                Err("未在 Windows 已配对蓝牙设备中找到 Shanling UP6".to_string())
            } else {
                let mut found: Option<(String, u64)> = None;
                loop {
                    let end = info.sz_name.iter().position(|&c| c == 0).unwrap_or(info.sz_name.len());
                    let name = String::from_utf16_lossy(&info.sz_name[..end]);
                    let lower = name.to_ascii_lowercase();
                    if lower.contains("up6") || lower.contains("shanling") {
                        found = Some((name, info.address));
                        break;
                    }
                    info = zeroed();
                    info.dw_size = size_of::<BluetoothDeviceInfo>() as u32;
                    if find_next(handle, &mut info) == 0 {
                        break;
                    }
                }
                find_close(handle);
                found.ok_or_else(|| "未在 Windows 已配对蓝牙设备中找到 Shanling UP6".to_string())
            }
        }
    };

    unsafe { FreeLibrary(hmod) };
    result
}

pub fn build_gaia_packet(cmd_id: u16, payload: &[u8]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8 + payload.len());
    pkt.push(0xFF); // SOF
    pkt.push(0x01); // Version 1
    pkt.push(0x00); // Flags (no checksum)
    pkt.push(payload.len() as u8);
    pkt.extend_from_slice(&GAIA_VENDOR_ID.to_be_bytes());
    pkt.extend_from_slice(&cmd_id.to_be_bytes());
    pkt.extend_from_slice(payload);
    pkt
}

#[derive(Debug, PartialEq, Eq)]
pub struct GaiaFrame {
    pub vendor_id: u16,
    pub cmd_id: u16,
    pub payload: Vec<u8>,
}

pub fn parse_gaia_packets(buf: &[u8]) -> (Vec<GaiaFrame>, usize) {
    let mut frames = Vec::new();
    let mut i = 0;
    let n = buf.len();
    while i < n {
        if buf[i] != 0xFF {
            i += 1;
            continue;
        }
        if i + 8 > n {
            break;
        }
        let version = buf[i + 1];
        if version != 0x01 {
            i += 1;
            continue;
        }
        let flags = buf[i + 2];
        let plen = buf[i + 3] as usize;
        let chk = if (flags & 0x01) != 0 { 1 } else { 0 };
        let total = 8 + plen + chk;
        if i + total > n {
            break;
        }
        let vendor_id = u16::from_be_bytes([buf[i + 4], buf[i + 5]]);
        let cmd_id = u16::from_be_bytes([buf[i + 6], buf[i + 7]]);
        let payload = buf[i + 8..i + 8 + plen].to_vec();
        frames.push(GaiaFrame {
            vendor_id,
            cmd_id,
            payload,
        });
        i += total;
    }
    (frames, i)
}

pub struct GaiaSession {
    sock: usize,
    rx_buf: Vec<u8>,
}

impl GaiaSession {
    pub fn connect(bt_addr: u64, timeout_ms: u32) -> Result<Self, String> {
        unsafe {
            let mut wsa: WsaData = zeroed();
            let rc = WSAStartup(0x0202, &mut wsa);
            if rc != 0 {
                return Err(format!("WSAStartup failed: {rc}"));
            }

            let mut last_err = 0;
            for uuid in [UUID_SPP, UUID_GAIA] {
                let s = socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM);
                if s == INVALID_SOCKET {
                    last_err = WSAGetLastError();
                    continue;
                }
                let tv = timeout_ms;
                setsockopt(
                    s,
                    SOL_SOCKET,
                    SO_RCVTIMEO,
                    &tv as *const u32 as *const c_void,
                    size_of::<u32>() as i32,
                );
                setsockopt(
                    s,
                    SOL_SOCKET,
                    SO_SNDTIMEO,
                    &tv as *const u32 as *const c_void,
                    size_of::<u32>() as i32,
                );

                let sa = SockAddrBth {
                    address_family: AF_BTH as u16,
                    bt_addr,
                    service_class_id: uuid,
                    port: 0,
                };
                if connect(
                    s,
                    &sa as *const SockAddrBth as *const c_void,
                    size_of::<SockAddrBth>() as i32,
                ) == 0
                {
                    return Ok(Self {
                        sock: s,
                        rx_buf: Vec::with_capacity(256),
                    });
                }
                last_err = WSAGetLastError();
                closesocket(s);
            }

            WSACleanup();
            Err(format!(
                "无法连接 UP6 ({}) RFCOMM (WSAError={last_err})",
                format_mac(bt_addr)
            ))
        }
    }

    pub fn request(&mut self, cmd_id: u16, payload: &[u8]) -> Result<Vec<u8>, String> {
        let pkt = build_gaia_packet(cmd_id, payload);
        let sent = unsafe { send(self.sock, pkt.as_ptr(), pkt.len() as i32, 0) };
        if sent != pkt.len() as i32 {
            let err = unsafe { WSAGetLastError() };
            return Err(format!("发送指令 0x{cmd_id:04X} 失败 (WSAError={err})"));
        }

        let expected_ack = cmd_id | CMD_ACK_MASK;
        let mut tmp = [0u8; 512];
        for _ in 0..10 {
            let n = unsafe { recv(self.sock, tmp.as_mut_ptr(), tmp.len() as i32, 0) };
            if n <= 0 {
                let err = unsafe { WSAGetLastError() };
                return Err(format!(
                    "等待 ACK 0x{expected_ack:04X} 超时/失败 (WSAError={err})"
                ));
            }
            self.rx_buf.extend_from_slice(&tmp[..n as usize]);
            let (frames, consumed) = parse_gaia_packets(&self.rx_buf);
            if consumed > 0 {
                self.rx_buf.drain(..consumed);
            }
            for f in frames {
                if f.vendor_id == GAIA_VENDOR_ID && f.cmd_id == expected_ack {
                    return Ok(f.payload);
                }
            }
        }
        Err(format!("未收到预期的 ACK 0x{expected_ack:04X}"))
    }

    pub fn query_status(&mut self) -> Result<Up6Status, String> {
        let ver_p = self.request(CMD_GET_API_VERSION, &[])?;
        let api_version = if ver_p.len() >= 4 && ver_p[0] == 0 {
            (ver_p[1], ver_p[2], ver_p[3])
        } else {
            (0, 0, 0)
        };

        let bat_p = self.request(CMD_GET_BATTERY_LEVEL, &[])?;
        if bat_p.len() < 3 || bat_p[0] != 0 {
            return Err(format!("读取电池电压失败: {:02X?}", bat_p));
        }
        let voltage_mv = u16::from_be_bytes([bat_p[1], bat_p[2]]);

        let chg_p = self.request(CMD_GET_CHARGING_SWITCH, &[])?;
        if chg_p.len() < 2 || chg_p[0] != 0 {
            return Err(format!("读取充电状态失败: {:02X?}", chg_p));
        }
        let charging = chg_p[1] == 1;

        Ok(Up6Status {
            voltage_mv,
            charging,
            api_version,
        })
    }

    pub fn set_charging(&mut self, enabled: bool) -> Result<Up6Status, String> {
        let p = self.request(CMD_SET_CHARGING_SWITCH, &[if enabled { 1 } else { 0 }])?;
        if p.is_empty() || p[0] != 0 {
            return Err(format!("设置充电开关失败: {:02X?}", p));
        }
        self.query_status()
    }
}

impl Drop for GaiaSession {
    fn drop(&mut self) {
        unsafe {
            if self.sock != INVALID_SOCKET {
                closesocket(self.sock);
                self.sock = INVALID_SOCKET;
                WSACleanup();
            }
        }
    }
}

pub fn resolve_target_addr(configured_mac: Option<&str>) -> Result<(String, u64), String> {
    if let Some(m) = configured_mac {
        let trimmed = m.trim();
        if !trimmed.is_empty() {
            let addr = parse_mac(trimmed)?;
            return Ok((format_mac(addr), addr));
        }
    }
    find_paired_up6()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sockaddr_bth_size() {
        assert_eq!(size_of::<SockAddrBth>(), 30);
    }

    #[test]
    fn test_mac_roundtrip() {
        let addr = parse_mac("AA:BB:CC:DD:EE:FF").unwrap();
        assert_eq!(format_mac(addr), "AA:BB:CC:DD:EE:FF");
    }

    #[test]
    fn test_approx_percent_calibrated() {
        let mk = |mv| Up6Status { voltage_mv: mv, charging: false, api_version: (0, 0, 3) };
        assert_eq!(mk(3400).approx_percent(), 0);
        assert_eq!(mk(3720).approx_percent(), 30);
        assert_eq!(mk(3980).approx_percent(), 82);
        assert_eq!(mk(4040).approx_percent(), 95);
        assert_eq!(mk(4194).approx_percent(), 100);
    }

    #[test]
    fn test_gaia_packet_build_and_parse() {
        let pkt = build_gaia_packet(CMD_SET_CHARGING_SWITCH, &[0x00]);
        assert_eq!(pkt, vec![0xFF, 0x01, 0x00, 0x01, 0x00, 0x0A, 0x02, 0x04, 0x00]);

        let ack = [0xFF, 0x01, 0x00, 0x03, 0x00, 0x0A, 0x83, 0x02, 0x00, 0x0F, 0xA0];
        let (frames, consumed) = parse_gaia_packets(&ack);
        assert_eq!(consumed, ack.len());
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].vendor_id, GAIA_VENDOR_ID);
        assert_eq!(frames[0].cmd_id, 0x8302);
        assert_eq!(u16::from_be_bytes([frames[0].payload[1], frames[0].payload[2]]), 4000);
    }
}
