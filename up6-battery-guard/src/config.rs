use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct Config {
    /// Bluetooth MAC address (e.g. "AA:BB:CC:DD:EE:FF"). Empty => auto-detect paired UP6.
    pub mac: Option<String>,
    /// Turn charging OFF when voltage >= this value (mV). Default: 3980 mV (~80% before UP6 USB-DAC CV knee ~4032-4042 mV).
    pub charge_off_mv: u16,
    /// Turn charging ON when voltage <= this value (mV). Default: 3720 mV (~30% under USB-DAC load).
    pub charge_on_mv: u16,
    /// Polling interval while discharging (Charging OFF), in seconds. Default: 1200s (20 min).
    pub poll_discharge_secs: u64,
    /// Polling interval while charging (Charging ON), in seconds. Default: 600s (10 min).
    pub poll_charge_secs: u64,
    /// Retry interval when UP6 is unreachable/offline, in seconds. Default: 300s (5 min).
    pub poll_offline_secs: u64,
    /// Auto-stop charging if voltage plateaus (spread <= charge_stall_delta_mv) for this many
    /// consecutive charging polls while above charge_on_mv + 150 mV. Set 0 to disable. Default: 3.
    pub charge_stall_polls: usize,
    /// Max voltage spread (mV) considered a CV plateau during charging. Default: 6 mV.
    pub charge_stall_delta_mv: u16,
    /// Master switch for Windows tray notifications (false disables all notifications).
    pub notify: bool,
    /// When true, routine charging ON/OFF switches stay silent and only abnormal alerts pop notifications.
    pub silent_routine: bool,
    /// Start with automatic charge guard enabled.
    pub auto_guard: bool,
    /// Enable external AFK sleep/wake hook when Windows display turns off and no audio is playing.
    /// No-op unless `afk_sleep_cmd` is configured.
    pub afk_hook_enabled: bool,
    /// Seconds to wait after display-off before confirming silence & running `afk_sleep_cmd`.
    pub afk_silence_delay_secs: u64,
    /// Re-check interval (seconds) when display is off while audio is still playing.
    pub afk_audio_check_secs: u64,
    /// Optional external command executed on AFK sleep (e.g. `uhubctl -l 1-1 -p 2 -a off` for PPPS USB hub).
    pub afk_sleep_cmd: Option<String>,
    /// Optional external command executed on display wake (e.g. `uhubctl -l 1-1 -p 2 -a on`).
    pub afk_wake_cmd: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mac: None,
            charge_off_mv: 3980,
            charge_on_mv: 3720,
            poll_discharge_secs: 1200, // 20 minutes
            poll_charge_secs: 600,     // 10 minutes
            poll_offline_secs: 300,    // 5 minutes
            charge_stall_polls: 3,     // 3 consecutive flat polls => CV plateau auto-cutoff
            charge_stall_delta_mv: 6,
            notify: true,
            silent_routine: true,
            auto_guard: true,
            afk_hook_enabled: true,
            afk_silence_delay_secs: 15,
            afk_audio_check_secs: 30,
            afk_sleep_cmd: None,
            afk_wake_cmd: None,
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
                "charge_stall_polls" => {
                    if let Ok(n) = val.parse::<usize>() {
                        cfg.charge_stall_polls = n;
                    }
                }
                "charge_stall_delta_mv" => {
                    if let Ok(n) = val.parse::<u16>() {
                        cfg.charge_stall_delta_mv = n.min(50);
                    }
                }
                "notify" => {
                    cfg.notify = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                }
                "silent_routine" => {
                    cfg.silent_routine = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                }
                "auto_guard" => {
                    cfg.auto_guard = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                }
                "afk_hook_enabled" => {
                    cfg.afk_hook_enabled = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                }
                "afk_silence_delay_secs" => {
                    if let Ok(n) = val.parse::<u64>() {
                        cfg.afk_silence_delay_secs = n.clamp(2, 600);
                    }
                }
                "afk_audio_check_secs" => {
                    if let Ok(n) = val.parse::<u64>() {
                        cfg.afk_audio_check_secs = n.clamp(5, 600);
                    }
                }
                "afk_sleep_cmd" => {
                    cfg.afk_sleep_cmd = if val.is_empty() { None } else { Some(val.to_string()) };
                }
                "afk_wake_cmd" => {
                    cfg.afk_wake_cmd = if val.is_empty() { None } else { Some(val.to_string()) };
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
# 实测 UP6 在 USB DAC 负载下充电至 ~4032-4042 mV 进入 CV 恒压平台，
# 因此默认上限设为 3980 mV（约 80%，在进入恒压平台前停充），下限 3720 mV（约 30%）
charge_off_mv = {off}
charge_on_mv = {on}

# 轮询间隔（单位：秒）
# 放电中（充电关）：默认 1200 秒 = 20 分钟
# 充电中（充电开）：默认 600 秒  = 10 分钟
# 设备离线重试：    默认 300 秒  = 5 分钟
poll_discharge_secs = {p_dis}
poll_charge_secs = {p_chg}
poll_offline_secs = {p_off}

# 恒压平台兜底防过充：充电时若高电压下连续 N 次巡检电压波动 <= delta mV，自动断充（设为 0 关闭）
charge_stall_polls = {stall_n}
charge_stall_delta_mv = {stall_d}

# 通知总开关：是否允许弹出 Windows 托盘通知 (true / false)
notify = {notify}

# 日常切换静默：开启后日常正常充/断电不弹通知，仅在恒压兜底/控电失败/异常低电/持续掉线等异常时告警 (true / false)
silent_routine = {silent_routine}

# 启动时是否开启自动托管 (true / false)
auto_guard = {auto_guard}

# 显示器自动关闭且无音频播放时的外部断电/通电钩子（默认留空不生效）
# 配合支持分口断 5V 的 PPPS USB Hub + uhubctl，可在息屏静音时物理切断 5V 让 UP6 退出 USB DAC 省电，鼠标唤醒时自动通电恢复
# 示例: afk_sleep_cmd = uhubctl -l 1-1 -p 2 -a off
# 示例: afk_wake_cmd  = uhubctl -l 1-1 -p 2 -a on
afk_hook_enabled = {afk_hook_enabled}
afk_silence_delay_secs = {afk_delay}
afk_audio_check_secs = {afk_audio_chk}
afk_sleep_cmd = {afk_sleep_cmd}
afk_wake_cmd = {afk_wake_cmd}
",
            mac = mac_str,
            off = self.charge_off_mv,
            on = self.charge_on_mv,
            p_dis = self.poll_discharge_secs,
            p_chg = self.poll_charge_secs,
            p_off = self.poll_offline_secs,
            stall_n = self.charge_stall_polls,
            stall_d = self.charge_stall_delta_mv,
            notify = self.notify,
            silent_routine = self.silent_routine,
            auto_guard = self.auto_guard,
            afk_hook_enabled = self.afk_hook_enabled,
            afk_delay = self.afk_silence_delay_secs,
            afk_audio_chk = self.afk_audio_check_secs,
            afk_sleep_cmd = self.afk_sleep_cmd.as_deref().unwrap_or(""),
            afk_wake_cmd = self.afk_wake_cmd.as_deref().unwrap_or(""),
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

    /// Detect CV plateau (battery stopped climbing at its charging ceiling) so charging
    /// can never get stuck ON even if `charge_off_mv` is configured above the hardware ceiling.
    pub fn is_charge_plateau(&self, recent_charging_mvs: &[u16]) -> bool {
        if self.charge_stall_polls < 2 || recent_charging_mvs.len() < self.charge_stall_polls {
            return false;
        }
        let window = &recent_charging_mvs[recent_charging_mvs.len() - self.charge_stall_polls..];
        let min_v = *window.iter().min().unwrap();
        let max_v = *window.iter().max().unwrap();
        // Only trigger plateau cutoff once voltage is well above charge_on_mv (avoids early-charge dip)
        let floor_mv = self.charge_on_mv.saturating_add(150);
        min_v >= floor_mv && max_v.saturating_sub(min_v) <= self.charge_stall_delta_mv
    }

    /// Persist a key=value setting in config.ini without losing user comments or other settings.
    pub fn persist_str_setting(path: &Path, key: &str, val_str: &str) -> std::io::Result<()> {
        if !path.exists() {
            let mut def = Self::default();
            match key {
                "silent_routine" => def.silent_routine = val_str == "true",
                "auto_guard" => def.auto_guard = val_str == "true",
                "afk_hook_enabled" => def.afk_hook_enabled = val_str == "true",
                _ => {}
            }
            return def.write_template(path);
        }
        let content = fs::read_to_string(path)?;
        let mut found = false;
        let mut out_lines: Vec<String> = Vec::new();
        for line in content.lines() {
            let code_part = line.split('#').next().unwrap_or("").trim();
            if let Some((k, _)) = code_part.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    out_lines.push(format!("{key} = {val_str}"));
                    found = true;
                    continue;
                }
            }
            out_lines.push(line.to_string());
        }
        if !found {
            if !out_lines.last().map(|l| l.is_empty()).unwrap_or(true) {
                out_lines.push(String::new());
            }
            out_lines.push(format!("{key} = {val_str}"));
        }
        let mut joined = out_lines.join("\n");
        joined.push('\n');
        fs::write(path, joined)
    }

    pub fn persist_bool_setting(path: &Path, key: &str, value: bool) -> std::io::Result<()> {
        Self::persist_str_setting(path, key, if value { "true" } else { "false" })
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
        let cfg = Config::default(); // 3720..3980
        assert_eq!(cfg.decide_charging(4040, true), Some(false));
        assert_eq!(cfg.decide_charging(3980, true), Some(false));
        assert_eq!(cfg.decide_charging(3980, false), None);
        assert_eq!(cfg.decide_charging(3850, true), None);
        assert_eq!(cfg.decide_charging(3850, false), None);
        assert_eq!(cfg.decide_charging(3720, false), Some(true));
        assert_eq!(cfg.decide_charging(3700, true), None);
    }

    #[test]
    fn test_plateau_detector() {
        let cfg = Config::default(); // stall_polls=3, delta=6, floor=3870
        // Still climbing in CC phase
        assert!(!cfg.is_charge_plateau(&[3924, 3978, 4032]));
        // Transition into CV
        assert!(!cfg.is_charge_plateau(&[3978, 4032, 4036]));
        // Real UP6 overnight plateau: 4036 -> 4040 -> 4040 -> 4042
        assert!(cfg.is_charge_plateau(&[4036, 4040, 4040]));
        assert!(cfg.is_charge_plateau(&[4040, 4040, 4042]));
        // Low voltage flat reading must NOT trigger plateau cutoff
        assert!(!cfg.is_charge_plateau(&[3730, 3732, 3731]));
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
            silent_routine = false
            afk_hook_enabled = false
            afk_silence_delay_secs = 20
            afk_sleep_cmd = uhubctl -a off
            afk_wake_cmd = uhubctl -a on
        ";
        let cfg = Config::parse(txt);
        assert_eq!(cfg.mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(cfg.charge_off_mv, 4020);
        assert_eq!(cfg.charge_on_mv, 3780);
        assert_eq!(cfg.poll_discharge_secs, 1800);
        assert_eq!(cfg.poll_charge_secs, 900);
        assert!(!cfg.notify);
        assert!(!cfg.silent_routine);
        assert!(!cfg.afk_hook_enabled);
        assert_eq!(cfg.afk_silence_delay_secs, 20);
        assert_eq!(cfg.afk_sleep_cmd.as_deref(), Some("uhubctl -a off"));
        assert_eq!(cfg.afk_wake_cmd.as_deref(), Some("uhubctl -a on"));
    }

    #[test]
    fn test_persist_bool_setting() {
        let path = std::env::temp_dir().join("up6_guard_test_persist.ini");
        let _ = fs::remove_file(&path);
        fs::write(&path, "# header\nnotify = true\nsilent_routine = true\n").unwrap();
        Config::persist_bool_setting(&path, "silent_routine", false).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.contains("# header"));
        assert!(after.contains("silent_routine = false"));
        assert!(!Config::parse(&after).silent_routine);
        let _ = fs::remove_file(&path);
    }
}
