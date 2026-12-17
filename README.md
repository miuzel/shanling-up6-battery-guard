# Shanling UP6 Battery Guard

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6.svg)](#)
[![Built with Rust](https://img.shields.io/badge/Rust-Zero%20Dependencies-orange.svg)](up6-battery-guard/Cargo.toml)

专为 **山灵 Shanling UP6** 桌面有线 USB DAC 场景打造的极轻量 Windows 系统托盘电池保姆程序（纯 Rust 零外部 crate 依赖，单文件约 **237 KB**）。

在保持 **USB-C 有线无损音频全程不断流** 的前提下，自动将 UP6 内部锂电池电芯电压维持在 **3.72 V – 3.98 V**（USB DAC 负载下约 30%–80%）的健康区间，避免长期插电满充鼓包与衰减。

---

## 为什么需要它？

将 UP6 长期插在电脑上当桌面 USB 解码耳放时，如果一直保持 USB 充电开启，电芯会长期处于 **4.15 V – 4.20 V** 满电高压浮充状态，加速锂电池老化与鼓包。

本程序通过读取 UP6 的**精确电芯电压（mV）**并自动控制 PMIC 充电开关，实现滞回保护闭环：

- 当电芯电压 **≥ 3980 mV**（约 80%，在 UP6 USB DAC 负载下实测 ~4032–4042 mV 即进入恒压平台）：自动下发关闭充电指令，切断充电回路；
- 当电芯电压 **≤ 3720 mV**（约 30%）：自动下发开启充电指令，恢复充电；
- **恒压平台兜底断充**：充电时若高电压下连续 3 次巡检电压几乎不再上升（波动 ≤ 6 mV），即使未触及设定上限也会自动断充，彻底杜绝卡死在恒压平台长充。

---

## 核心特性

- **零外部依赖、单文件极轻量**：纯 Rust 直接调用原生 Win32 API（Winsock2 / BluetoothApis / Shell32 / GDI32），无运行时依赖，无黑框控制台，Release 体积仅 ~237 KB。
- **USB 音频与蓝牙控电无感共存**：音频继续走 XMOS XU316 有线 USB-C；控电仅在轮询时刻按需发起毫秒级蓝牙 RFCOMM SPP 短连接，查完立刻关闭 Socket，**零断流、零常驻占线**。
- **精确电压滞回 + 自适应轮询**：
  - 放电中（充电关）：默认每 **20 分钟**（`1200s`）巡检一次
  - 充电中（充电开）：默认每 **10 分钟**（`600s`）巡检一次
  - 设备离线重试：默认每 **5 分钟**（`300s`）重试一次
- **息屏静音外部断电钩子（AFK 联动，可选）**：监听原生 `GUID_CONSOLE_DISPLAY_STATE` 显示器关闭/唤醒事件，结合 WASAPI 音频峰值检测——仅在**显示器自动关闭且当前无音频播放**时执行 `afk_sleep_cmd`，鼠标/键盘唤醒显示器时执行 `afk_wake_cmd`（息屏听歌不会被误触，不改动 UP6 音频参数）。
  - *实测说明*：UP6 的 XU316 固件在 USB 停流（Thesycon `On when Needed`）或软禁用 USB 时仍保持后端 DAC/耳放供电；如需真正降低 AFK 待机功耗，可搭配支持分口断 5V 的 PPPS USB Hub 与 `uhubctl` 填入 `afk_sleep_cmd` / `afk_wake_cmd`。
- **原生 Windows 系统托盘**：
  - 动态绘制电池状态图标（绿 = 健康放电、蓝带闪电 = 充电中、橙 = 超出设定区间、灰 = 离线）
  - 悬停显示实时电压、约估电量、充电状态与更新时间；双击立即检测
  - 右键菜单支持：立即检测（重载 `config.ini`）、开启/暂停自动托管、**日常切换静默（仅弹异常告警）**、手动开/关充电、开机自启动（`HKCU\...\Run`）、打开配置文件、查看日志、退出
  - 内置单实例互斥锁，支持 `explorer.exe` 重启后自动重建托盘图标

---

## 前置准备（一次性设置，实现 USB 不断流）

UP6 固件默认**蓝牙音频优先**：如果 Windows 连上了 UP6 的蓝牙音频（A2DP/HFP），UP6 会自动切出 USB DAC 模式。只需禁用蓝牙音频服务、保留配对即可完美共存：

1. 在 Windows **设置 → 蓝牙和其他设备** 中与 **Shanling UP6** 完成配对，配对后点击**断开连接**（**不要删除配对**）。
2. 按 `Win + R` 打开旧版 **设备和打印机**：
   ```text
   shell:::{A8A91A66-3A7D-4424-8D24-04E180695C7A}
   ```
3. 右键 **Shanling UP6 → 属性 → 服务**，**取消勾选**：
   - `音频接收器`（Audio Sink / A2DP）
   - `免提电话`（Hands-Free / HFP）
   - `远程控制`（AVRCP）
   点击确定保存。
4. 通过 USB-C 将 UP6 接入电脑（保持在 **USB DAC 声卡模式**）。

此后无需在 Windows 蓝牙设置里手动“连接”，`up6-battery-guard.exe` 会在需要时直接按 SPP UUID 与 UP6 通信。

---

## 快速开始

### 1. 从源码编译（Windows MSVC）

前置依赖：Rust 工具链（`x86_64-pc-windows-msvc`）与 Visual Studio Build Tools（C++ 链接器与 Windows SDK）。

```powershell
cd up6-battery-guard
cargo test
cargo build --release
```

编译产物位于 `up6-battery-guard\target\release\up6-battery-guard.exe`，可复制到任意目录独立运行。

### 2. 托盘常驻运行

直接双击运行 `up6-battery-guard.exe`，程序将在右下角系统托盘静默启动，并在同目录自动生成默认配置文件 `config.ini`。

### 3. 配置文件说明（`config.ini`）

```ini
# UP6 蓝牙 MAC 地址（留空则自动从 Windows 已配对设备中识别 Shanling UP6）
mac =

# 电池电压滞回区间（单位：毫伏 mV）
# 实测 UP6 在 USB DAC 负载下充电至 ~4032-4042 mV 进入 CV 恒压平台，
# 因此默认上限设为 3980 mV（约 80%），下限 3720 mV（约 30%）
charge_off_mv = 3980
charge_on_mv = 3720

# 自适应轮询间隔（单位：秒）
poll_discharge_secs = 1200   # 放电中：20 分钟
poll_charge_secs = 600       # 充电中：10 分钟
poll_offline_secs = 300      # 离线重试：5 分钟

# 恒压平台兜底防过充：高电压下连续 N 次巡检波动 <= delta mV 即自动断充（0 表示关闭）
charge_stall_polls = 3
charge_stall_delta_mv = 6

# 通知总开关：是否允许弹出 Windows 托盘通知
notify = true

# 日常切换静默：开启后日常正常充/断电静默不弹窗，仅在异常告警时弹窗（恒压平台兜底、控电失败/验证不一致、异常低电、连续掉线）
silent_routine = true

# 启动时是否开启自动托管
auto_guard = true

# 显示器自动关闭且无音频播放时的外部断电/通电钩子（默认留空不生效）
# 配合支持分口断 5V 的 PPPS USB Hub + uhubctl，可物理切断 5V 让 UP6 退出 USB DAC 省电
afk_hook_enabled = true
afk_silence_delay_secs = 15
afk_audio_check_secs = 30
afk_sleep_cmd =
afk_wake_cmd =
```

修改 `config.ini` 后，在托盘右键点击 **「立即检测 (刷新配置)」** 即可生效，无需重启。

### 4. CLI 命令行调试模式

同一可执行文件也支持命令行单次执行（在 PowerShell 中通过 `| Out-String` 等待 GUI 子系统进程输出）：

```powershell
# 查看当前电压与充电状态
.\up6-battery-guard.exe --status | Out-String

# 按 config.ini 规则执行一次自动判断并退出
.\up6-battery-guard.exe --once | Out-String

# 手动开 / 关充电
.\up6-battery-guard.exe --charge-on | Out-String
.\up6-battery-guard.exe --charge-off | Out-String

# 手动指定蓝牙 MAC
.\up6-battery-guard.exe --mac AA:BB:CC:DD:EE:FF --status | Out-String
```

---

## UP6 控制协议笔记

UP6 内部采用 **XMOS XU316（USB Audio）+ Qualcomm QCC5125（蓝牙与整机 PMIC/菜单主控）** 双芯片架构。实测确认 UP6 的 USB HID 接口（`VID=0x20B1, PID=0x301F, MI_03`）不承载电池/充电控制指令，官方控制统一走 **Qualcomm GAIA over Bluetooth RFCOMM SPP**：

- **RFCOMM Service UUID**：`00001101-0000-1000-8000-00805f9b34fb`（兼容 GAIA `00001107-d102-11e1-9b23-00025b00a5a5`）
- **帧结构**（Big-Endian，Vendor ID = `0x000A`，无校验字节）：
  ```text
  FF 01 00 <payload_len> 00 0A <cmd_hi> <cmd_lo> [payload...]
  ```
- **核心指令表**：

| 功能 | Command ID | 请求报文（Hex） | ACK 回复解析（`cmd \| 0x8000`） |
| --- | --- | --- | --- |
| 查询电池电压 (mV) | `0x0302` | `FF 01 00 00 00 0A 03 02` | `payload[0]=0x00`，`payload[1..2]` 为大端 uint16 毫伏值 |
| 查询充电开关状态 | `0x0284` | `FF 01 00 00 00 0A 02 84` | `payload[0]=0x00`，`payload[1]`：`0x01`=开 / `0x00`=关 |
| 开启 USB 充电 | `0x0204` | `FF 01 00 01 00 0A 02 04 01` | `payload[0]=0x00` 表示成功 |
| 关闭 USB 充电 | `0x0204` | `FF 01 00 01 00 0A 02 04 00` | `payload[0]=0x00` 表示成功 |
| 查询 API 版本 | `0x0300` | `FF 01 00 00 00 0A 03 00` | `payload[1..3]` 为 `major.minor.patch` |

---

## 目录结构

```text
.
├── LICENSE                   # MIT 开源协议
├── README.md                 # 项目文档
├── up6-battery-guard/        # 纯 Rust 零依赖 Windows 系统托盘守护程序
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs           # 入口与 CLI 模式
│       ├── gaia.rs           # Winsock2 RFCOMM + GAIA 协议客户端
│       ├── config.rs         # 配置解析、电压滞回策略与日志轮转
│       ├── power.rs          # 显示器休眠监听、WASAPI 音频检测与外部命令钩子
│       └── tray.rs           # 原生 Win32 托盘、动态图标、菜单与开机自启
└── tools/                    # 零依赖 Python 硬件探测与协议验证脚本
    ├── up6_gaia_probe.py     # UP6 GAIA 电压查询与充断电验证 CLI
    ├── tusbaudio_streaming.py# Shanling/Thesycon 驱动 Always On / On when Needed 切换工具
    ├── probe_bt_classic.py   # Windows 已配对蓝牙经典设备扫描
    ├── probe_devices.py      # Windows USB / HID / 蓝牙设备枚举
    ├── probe_shanling_hid.py # UP6 USB HID 描述符与 Report Caps 读取
    └── probe_up6_hid_ro.py   # UP6 USB HID 只读验证脚本
```

---

## 免责声明

本项目为个人研究与自用工具，与山灵（Shanling）官方无任何关联。所有控制指令均在真实设备（Shanling UP6）上验证，但固件更新可能导致协议变化，使用风险由使用者自行承担。

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
