#![windows_subsystem = "windows"]

mod config;
mod gaia;
mod power;
mod tray;

use crate::config::Config;
use crate::gaia::{resolve_target_addr, GaiaSession};

const ATTACH_PARENT_PROCESS: u32 = u32::MAX;

#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(dw_process_id: u32) -> i32;
}

fn run_cli(args: &[String]) -> i32 {
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let cfg = Config::load_or_create();
    let mut mac_override: Option<String> = None;
    let mut action = "status";

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mac" if i + 1 < args.len() => {
                mac_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--status" => {
                action = "status";
                i += 1;
            }
            "--charge-on" => {
                action = "charge-on";
                i += 1;
            }
            "--charge-off" => {
                action = "charge-off";
                i += 1;
            }
            "--once" => {
                action = "once";
                i += 1;
            }
            "--check-audio" => {
                action = "check-audio";
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "Shanling UP6 Battery Guard\n\
                     无参数运行: 启动 Windows 系统托盘守护进程\n\
                     CLI 参数:\n\
                       --status            读取当前电压与充电状态\n\
                       --once              执行一次自动控电策略并退出\n\
                       --charge-on         强制开启充电\n\
                       --charge-off        强制关闭充电\n\
                       --check-audio       检测当前 Windows 是否有音频正在播放\n\
                       --mac <MAC>         指定 UP6 蓝牙 MAC 地址"
                );
                return 0;
            }
            other => {
                eprintln!("未知参数: {other}");
                return 2;
            }
        }
    }

    if action == "check-audio" {
        return match power::is_audio_playing() {
            Ok((playing, peak)) => {
                println!("Audio Playing: {} (peak={:.5})", if playing { "YES" } else { "NO" }, peak);
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        };
    }

    let mac_ref = mac_override.as_deref().or(cfg.mac.as_deref());
    let (label, addr) = match resolve_target_addr(mac_ref) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Error: {e}");
            return 1;
        }
    };

    let mut sess = match GaiaSession::connect(addr, 3000) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Error: {e}");
            return 1;
        }
    };

    let res = match action {
        "status" => sess.query_status(),
        "charge-on" => sess.set_charging(true),
        "charge-off" => sess.set_charging(false),
        "once" => sess.query_status().and_then(|st| {
            if let Some(target) = cfg.decide_charging(st.voltage_mv, st.charging) {
                println!(
                    "Auto-guard triggered at {} mV: switching charging -> {}",
                    st.voltage_mv,
                    if target { "ON" } else { "OFF" }
                );
                sess.set_charging(target)
            } else {
                Ok(st)
            }
        }),
        _ => unreachable!(),
    };

    match res {
        Ok(st) => {
            println!("Device:          {label} ({:012X})", addr);
            println!("API Version:     {}.{}.{}", st.api_version.0, st.api_version.1, st.api_version.2);
            println!(
                "Battery Voltage: {} mV ({:.3} V, ~{}%)",
                st.voltage_mv,
                st.voltage_mv as f32 / 1000.0,
                st.approx_percent()
            );
            println!("Charging Switch: {}", if st.charging { "ON" } else { "OFF" });
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(run_cli(&args));
    }

    if let Err(e) = tray::run_tray_app() {
        config::append_log(&format!("Fatal error: {e}"));
    }
}
