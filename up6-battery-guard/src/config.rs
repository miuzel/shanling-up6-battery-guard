use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct Config {
    /// Bluetooth MAC address (e.g. "AA:BB:CC:DD:EE:FF"). Empty => auto-detect paired UP6.
    pub mac: Option<String>,
    /// Turn charging OFF when voltage >= this value (mV). Default: 4050 mV (~80%).
    pub charge_off_mv: u16,
    /// Turn charging ON when voltage <= this value (mV). Default: 3750 mV (~30%).
    pub charge_on_mv: u16,
    /// Polling interval while discharging (Charging OFF), in seconds. Default: 1200s (20 min).
    pub poll_discharge_secs: u64,
    /// Polling interval while charging (Charging ON), in seconds. Default: 600s (10 min).
    pub poll_charge_secs: u64,
    /// Retry interval when UP6 is unreachable/offline, in seconds. Default: 300s (5 min).
    pub poll_offline_secs: u64,
    /// Show Windows tray balloon notification when toggling charging state.
    pub notify: bool,
    /// Start with automatic charge guard enabled.
    pub auto_guard: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mac: None,
            charge_off_mv: 4050,
            charge_on_mv: 3750,
            poll_discharge_secs: 1200, // 20 minutes
            poll_charge_secs: 600,     // 10 minutes
            poll_offline_secs: 300,    // 5 minutes
            notify: true,
            auto_guard: true,
        }
    }
}

impl Config {
    pub fn exe_dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn config_path() -> PathBuf {
        Self::exe_dir().join("config.ini")
    }

    pub fn log_path() -> PathBuf {
        Self::exe_dir().join("up6-battery-guard.log")
    }

    pub fn load_or_create() -> Self {
        let path = Self::config_path();
        if !path.exists() {
            let def = Self::default();
            let _ = def.write_template(&path);
            return def;
        }
        match fs::read_to_string(&path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "mac" => {
                    if val.is_empty() {
                        cfg.mac = None;
                    } else {
                        cfg.mac = Some(val.to_string());
                    }
                }
                "charge_off_mv" => {
                    if let Ok(n) = val.parse::<u16>() {
                        if (3600..=4250).contains(&n) {
                            cfg.charge_off_mv = n;
                        }
                    }
                }
                "charge_on_mv" => {
                    if let Ok(n) = val.parse::<u16>() {
                        if (3300..=4100).contains(&n) {
                            cfg.charge_on_mv = n;
                        }
                    }
                }
                "poll_discharge_secs" => {
                    if let Ok(n) = val.parse::<u64>() {
                        cfg.poll_discharge_secs = n.max(30);
                    }
                }
                "poll_charge_secs" => {
                    if let Ok(n) = val.parse::<u64>() {
                        cfg.poll_charge_secs = n.max(30);
                    }
                }
                "poll_offline_secs" => {
                    if let Ok(n) = val.parse::<u64>() {
                        cfg.poll_offline_secs = n.max(30);
                    }
                }
                "notify" => {
                    cfg.notify = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                }
                "auto_guard" => {
                    cfg.auto_guard = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                }
                _ => {}
            }
        }
        if cfg.charge_on_mv >= cfg.charge_off_mv {
            cfg.charge_on_mv = cfg.charge_off_mv.saturating_sub(150);
        }
        cfg
    }

    pub fn write_template(&self, path: &Path) -> std::io::Result<()> {
        let mac_str = self.mac.as_deref().unwrap_or("");
        let text = format!(
            "\
# Shanling UP6 Battery Guard 配置文件
# 修改后可在托盘菜单点击「立即检测」或重启程序生效

# UP6 蓝牙 MAC 地址（留空则自动从 Windows 已配对设备中识别 Shanling UP6）
mac = {mac}

# 电池电压滞回区间（单位：毫伏 mV）
# 当电压 >= charge_off_mv 时自动关闭充电（默认 4050 mV ≈ 80%）
# 当电压 <= charge_on_mv  时自动开启充电（默认 3750 mV ≈ 30%）
charge_off_mv = {off}
charge_on_mv = {on}

# 轮询间隔（单位：秒）
# 放电中（充电关）：默认 1200 秒 = 20 分钟
# 充电中（充电开）：默认 600 秒  = 10 分钟
# 设备离线重试：    默认 300 秒  = 5 分钟
poll_discharge_secs = {p_dis}
poll_charge_secs = {p_chg}
poll_offline_secs = {p_off}

# 自动切换充电状态时是否弹出 Windows 托盘通知 (true / false)
notify = {notify}

# 启动时是否开启自动托管 (true / false)
auto_guard = {auto_guard}
",
            mac = mac_str,
            off = self.charge_off_mv,
            on = self.charge_on_mv,
            p_dis = self.poll_discharge_secs,
            p_chg = self.poll_charge_secs,
            p_off = self.poll_offline_secs,
            notify = self.notify,
            auto_guard = self.auto_guard,
        );
        fs::write(path, text)
    }

    /// Decide desired charging action based on hysteresis thresholds.
    /// Returns `Some(true)` to enable charging, `Some(false)` to disable charging, or `None` to keep current state.
    pub fn decide_charging(&self, voltage_mv: u16, currently_charging: bool) -> Option<bool> {
        if voltage_mv >= self.charge_off_mv && currently_charging {
            Some(false)
        } else if voltage_mv <= self.charge_on_mv && !currently_charging {
            Some(true)
        } else {
            None
        }
    }
}

pub fn append_log(msg: &str) {
    let path = Config::log_path();
    // Simple log rotation if larger than 256 KB
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 256 * 1024 {
            let backup = path.with_extension("log.old");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(&path, &backup);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let ts = local_timestamp_string();
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

#[repr(C)]
struct SystemTimeWin {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

extern "system" {
    fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
}

pub fn local_timestamp_string() -> String {
    let mut st = SystemTimeWin {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        millis: 0,
    };
    unsafe { GetLocalTime(&mut st) };
    if st.year > 0 {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            st.year, st.month, st.day, st.hour, st.minute, st.second
        )
    } else {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("epoch:{secs}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hysteresis_logic() {
        let cfg = Config::default(); // 3750..4050
        assert_eq!(cfg.decide_charging(4150, true), Some(false));
        assert_eq!(cfg.decide_charging(4050, true), Some(false));
        assert_eq!(cfg.decide_charging(4050, false), None);
        assert_eq!(cfg.decide_charging(3900, true), None);
        assert_eq!(cfg.decide_charging(3900, false), None);
        assert_eq!(cfg.decide_charging(3750, false), Some(true));
        assert_eq!(cfg.decide_charging(3700, true), None);
    }

    #[test]
    fn test_config_parse() {
        let txt = "
            # comment
            mac = AA:BB:CC:DD:EE:FF
            charge_off_mv = 4020
            charge_on_mv = 3780
            poll_discharge_secs = 1800
            poll_charge_secs = 900
            notify = false
        ";
        let cfg = Config::parse(txt);
        assert_eq!(cfg.mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(cfg.charge_off_mv, 4020);
        assert_eq!(cfg.charge_on_mv, 3780);
        assert_eq!(cfg.poll_discharge_secs, 1800);
        assert_eq!(cfg.poll_charge_secs, 900);
        assert!(!cfg.notify);
    }
}
