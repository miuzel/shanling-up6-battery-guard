# Shanling UP6 Battery Guard

极轻量的 Windows 系统托盘守护程序（纯 Rust 零外部依赖，单文件约 **237 KB**），用于在 **USB DAC 有线听歌** 时自动将山灵 **Shanling UP6** 的电芯电压维持在 **3.75V – 4.05V**（约 30%–80%）的健康区间，延长锂电池循环寿命且**完全不断 USB 音频流**。

## 目录结构

```text
.
├── up6-battery-guard/     # 纯 Rust 零依赖 Windows 系统托盘守护程序源码
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs        # 入口与 CLI 调试模式 (--status / --once / --charge-on / --charge-off)
│       ├── gaia.rs        # Winsock2 Bluetooth RFCOMM + 高通 GAIA 协议实现
│       ├── config.rs      # config.ini 配置解析、电压滞回策略与日志轮转
│       └── tray.rs        # 原生 Win32 系统托盘、动态电池图标、右键菜单与开机自启
└── tools/                 # 零依赖 Python 硬件探测与协议验证脚本
    ├── up6_gaia_probe.py  # UP6 GAIA 电压查询与充电开关 CLI 探针
    ├── probe_bt_classic.py# Windows 已配对蓝牙设备枚举
    ├── probe_devices.py   # Windows USB / HID / 蓝牙设备节点枚举
    ├── probe_shanling_hid.py # UP6 USB HID 描述符与 Report Caps 检查
    └── probe_up6_hid_ro.py   # UP6 USB HID 只读探针（用于确认 HID 不承载控电协议）
```

## 协议与共存原理

1. **控制协议（Qualcomm GAIA over Bluetooth RFCOMM SPP）**：
   - 服务 UUID：`00001101-0000-1000-8000-00805f9b34fb`（兼容 GAIA `00001107-d102-11e1-9b23-00025b00a5a5`）
   - 帧格式（大端，Vendor ID = `0x000A`，无校验位）：
     `FF 01 00 <len> 00 0A <cmd_hi> <cmd_lo> [payload...]`
   - 核心指令：
     - `0x0302`：查询实时电芯电压（ACK `payload[1..2]` 为大端 uint16 毫伏值 `mV`）
     - `0x0284`：查询当前充电开关状态（ACK `payload[1]`：`0x01`=开 / `0x00`=关）
     - `0x0204`：设置充电开关（`[0x01]` 开充电 / `[0x00]` 关充电）
     - `0x0300`：查询 GAIA API 版本
2. **USB-C 有线音频 + 蓝牙控电无感共存**：
   - 在 Windows 蓝牙设置中完成与 **Shanling UP6** 的配对后，打开旧版控制面板的 **设备和打印机**（`Win+R` 运行 `shell:::{A8A91A66-3A7D-4424-8D24-04E180695C7A}`），右键 **Shanling UP6 → 属性 → 服务**，**取消勾选** `音频接收器`、`免提电话`、`远程控制`。
   - 这样 UP6 会稳定保持在 **USB DAC 声卡模式**（XMOS XU316 无损有线音频）；本程序只在轮询时刻按需建立毫秒级 RFCOMM SPP 短连接并在查完后立刻断开，**零断流、零常驻占线**。

## 快速开始

### 1. 从源码编译（Windows MSVC）

```powershell
cd up6-battery-guard
cargo test
cargo build --release
```

编译产物位于 `up6-battery-guard\target\release\up6-battery-guard.exe`。

### 2. 运行与托盘交互

- 双击运行 `up6-battery-guard.exe`（无控制台黑框，常驻任务栏托盘）。
- 首次运行会自动在 `.exe` 同目录生成 `config.ini`：
  - **电压滞回区间**：`>= 4050 mV` 自动关充电，`<= 3750 mV` 自动开充电
  - **自适应轮询**：放电中（充电关）默认 **20 分钟**（`1200s`），充电中（充电开）默认 **10 分钟**（`600s`），离线重试默认 **5 分钟**（`300s`）
- **托盘操作**：
  - 悬停：查看实时电压、约估电量、充电状态与更新时间
  - 双击：立即检测并刷新
  - 右键菜单：立即检测（重载配置）、自动控电托管开关、手动开/关充电、开机自启动、打开 `config.ini`、查看运行日志、退出

### 3. CLI 调试模式

```powershell
.\up6-battery-guard.exe --status | Out-String
.\up6-battery-guard.exe --once | Out-String
.\up6-battery-guard.exe --charge-on | Out-String
.\up6-battery-guard.exe --charge-off | Out-String
```
