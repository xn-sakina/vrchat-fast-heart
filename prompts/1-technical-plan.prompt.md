# 心率上报本机 APP 技术方案

## 目标

实现一个低内存、跨平台、可直接启动的本机桌面 APP：

- 运动设备通过蓝牙 BLE 连接到当前电脑。
- APP 按国际标准 BLE Heart Rate Service 获取最新心率。
- APP 将最新心率每秒通过 OSC 上报到用户配置的 host、port、path。
- Windows 构建为可直接启动的 .exe，启动时不出现 terminal。
- macOS 构建为可点击启动的 .app，同时保留命令行启动能力，点击启动时不出现黑色 terminal。
- 不使用 Electron。
- 做好配置持久化、错误提示、日志展示、优雅退出、自动重连、上报失败重试、防熄屏。

本方案按最终成品实现，不拆 MVP。

## 技术栈

首选技术栈：

~~~text
Rust + eframe/egui + btleplug + rosc + directories + serde_json + tracing + tokio
~~~

具体第三方库：

| 功能 | 库 | 用途 |
|---|---|---|
| GUI | eframe / egui | 原生轻量桌面窗口、表单、按钮、列表、日志区域 |
| BLE | btleplug | 跨平台 BLE 扫描、连接、GATT service / characteristic 查询、notification 订阅 |
| OSC | rosc | 构造和编码 OSC packet，通过 UDP 发送 |
| 配置目录 | directories | 获取用户全局配置目录，避免手写平台路径 |
| 配置文件 | serde_json | 将 settings.json 序列化 / 反序列化为 Settings |
| 原子写入辅助 | tempfile | 先写临时文件，再 rename 到 settings.json，避免半截配置 |
| 序列化 | serde | Settings 结构体序列化 / 反序列化 |
| 异步运行时 | tokio | BLE 事件、OSC 上报循环、定时任务、后台任务 |
| 任务取消 | tokio-util CancellationToken | 优雅停止扫描、连接、订阅、上报、防熄屏任务 |
| 错误处理 | anyhow / thiserror | 应用层快速传播错误，领域错误可读化 |
| 日志 | tracing | 统一记录运行日志，并接入窗口底部日志区域 |
| UUID | uuid | BLE service / characteristic UUID 管理 |
| Windows API | windows | Windows 防熄屏 SetThreadExecutionState |

选择 eframe/egui 的原因：

- 这个 APP 是工具型窗口：配置表单、设备列表、心率数字、状态按钮、日志区域。
- egui 对这类 UI 代码量少，不需要前端框架、不需要 webview、不需要前后端桥接。
- 相比 Slint / Iced，egui 的样板代码更少。
- 相比 Tauri，egui 避免了 Web UI 和 Rust 后端通信层，整体更直接。
- 相比 Electron，内存占用和打包体积更低。

## 项目结构

~~~text
src/
  main.rs
  app.rs
  config.rs
  ble.rs
  heart_rate.rs
  osc.rs
  keep_alive.rs
  log_buffer.rs
  error.rs
~~~

职责划分：

| 文件 | 职责 |
|---|---|
| main.rs | 启动 tokio runtime、启动 eframe 窗口、初始化日志 |
| app.rs | egui UI、AppState、按钮状态、用户交互、事件消费 |
| config.rs | Settings、DraftSettings、配置加载、校验、保存、取消修改 |
| ble.rs | 蓝牙 adapter 检测、扫描、设备列表、连接、断开、订阅 notification |
| heart_rate.rs | BLE Heart Rate Measurement 解析 |
| osc.rs | OSC 地址校验、UDP socket、每秒上报、失败重试 |
| keep_alive.rs | macOS caffeinate、Windows SetThreadExecutionState |
| log_buffer.rs | UI 内存日志 ring buffer |
| error.rs | 用户可读错误类型和错误文案 |

## 应用状态模型

统一用 AppState 管理 UI 状态，后台任务只通过事件更新 AppState。

~~~rust
struct AppState {
    bluetooth: BluetoothState,
    device: DeviceState,
    report: ReportState,
    config: ConfigState,
    settings: Settings,
    draft_settings: DraftSettings,
    devices: Vec<DiscoveredDevice>,
    latest_heart_rate: Option<HeartRateSnapshot>,
    logs: LogBuffer,
}
~~~

蓝牙状态：

~~~rust
enum BluetoothState {
    Unknown,
    Unavailable,
    PoweredOff,
    PoweredOn,
    Scanning,
    Error(String),
}
~~~

设备状态：

~~~rust
enum DeviceState {
    None,
    Scanning,
    Connecting(DeviceId),
    Connected(ConnectedDevice),
    Unsupported(DeviceId, String),
    Disconnected(Option<DeviceId>),
    Error(String),
}
~~~

上报状态：

~~~rust
enum ReportState {
    Idle,
    Starting,
    Reporting,
    Stopping,
    Failed(String),
}
~~~

配置状态：

~~~rust
enum ConfigState {
    Clean,
    Dirty,
    Saving,
    Invalid(String),
}
~~~

## 事件模型

后台任务不能直接改 UI 状态，只向 UI 发送事件。

~~~rust
enum AppEvent {
    BluetoothStateChanged(BluetoothState),
    DevicesUpdated(Vec<DiscoveredDevice>),
    DeviceConnecting(DeviceId),
    DeviceConnected(ConnectedDevice),
    DeviceUnsupported { device_id: DeviceId, reason: String },
    DeviceDisconnected { device_id: Option<DeviceId>, reason: String },
    HeartRateUpdated(HeartRateSnapshot),
    HeartRateStale,
    ReportStarted,
    ReportSendFailed { error: String, failed_count: u8 },
    ReportStopped { reason: String },
    Log(LogLevel, String),
}
~~~

UI 每帧从 channel 中 drain events，并更新 AppState。

## 配置设计

配置通过 directories 定位用户全局配置目录，通过 serde_json 读写 settings.json。

APP 名称建议：

~~~text
vrchat-fast-heart
~~~

配置文件逻辑路径：

~~~text
macOS:   ~/.config/vrchat-fast-heart/settings.json
Windows: %APPDATA%/vrchat-fast-heart/settings.json
~~~

Settings：

~~~rust
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Settings {
    osc_host: String,
    osc_port: u16,
    osc_path: String,
    last_device_id: Option<String>,
    last_device_name: Option<String>,
}
~~~

默认值：

~~~text
osc_host = "127.0.0.1"
osc_port = 9000
osc_path = "/avatar/parameters/HeartRate"
last_device_id = null
last_device_name = null
~~~

配置校验：

- host 非空。
- port 范围必须为 1 到 65535。
- osc_path 必须以 / 开头。
- osc_path 不能为空。
- osc_path 不允许空格。
- osc_path 必须符合 OSC address 基本可用格式。

配置交互规则：

- UI 中编辑的是 draft_settings。
- 只要 draft_settings 和 settings 不一致，config 状态就是 Dirty。
- Dirty 状态下不能开始 OSC 上报。
- 点击保存时先校验，校验通过后写入 settings.json，再更新 settings。
- 点击取消时 draft_settings 恢复为 settings。
- 退出时不保存 Dirty 配置，避免用户未确认修改被偷偷持久化。
- 保存配置必须使用原子写入策略，至少要保证写入失败不会留下半截 settings 文件；保存失败时 UI 保持 Dirty 并提示用户。
- last_device_id / last_device_name 属于自动重连状态，不通过 draft_settings 编辑。
- 用户主动点击设备并成功连接、且确认可读取标准心率数据后，立即持久化 last_device_id / last_device_name。
- 自动重连成功时可以刷新 last_device_name，但 name fallback 匹配成功时不能静默覆盖 last_device_id，必须在日志中说明匹配来源，避免误连后污染下次默认设备。

## BLE 心率协议

使用 BLE 标准 Heart Rate Service：

~~~text
Service UUID:        0000180d-0000-1000-8000-00805f9b34fb
Characteristic UUID: 00002a37-0000-1000-8000-00805f9b34fb
~~~

连接流程：

1. 检测 BLE adapter。
2. 若蓝牙不可用或关闭，在 UI 显示明确状态。
3. 蓝牙可用时持续扫描。
4. 每几秒刷新一次设备列表。
5. 若存在上次连接设备，发现后自动连接。
6. 用户点击设备时停止当前连接尝试，发起新的连接。
7. 连接成功后 discover services。
8. 检查 Heart Rate Service。
9. 检查 Heart Rate Measurement characteristic。
10. 订阅 characteristic notification。
11. 订阅成功后等待首个合法 Heart Rate Measurement notification。
12. 收到 notification 后解析最新心率。
13. 如果订阅成功但在超时时间内没有收到合法心率值，提示“设备支持标准心率服务，但暂未上报心率或无法读取心率”，保持不可发送状态。

Heart Rate Measurement 解析规则：

- 第 1 个 byte 是 flags。
- flags bit 0 = 0：heart rate 是后续 1 byte，u8。
- flags bit 0 = 1：heart rate 是后续 2 bytes，u16 little-endian。
- 其他字段如 sensor contact、energy expended、RR interval 可以跳过，但解析时必须正确移动 offset，避免误读。

心率新鲜度：

~~~rust
struct HeartRateSnapshot {
    bpm: u16,
    received_at: Instant,
}
~~~

- 收到 notification 后立即更新 latest_heart_rate。
- UI 显示最新 bpm。
- 若超过 3 秒没有新 notification，标记为 stale。
- stale 时心率显示为灰色。
- fresh 且设备连接时心率显示为红色。
- stale 状态不能开始新的 OSC 上报。
- 上报中变 stale 时不能继续发送旧心率值。
- 上报中变 stale 时应暂停本次 tick 的发送并提示“等待最新心率”，如果连续超过超时时间仍无 fresh 心率，则自动停止上报。
- 设备断开时必须立即停止上报，清理连接状态并提示用户。
- “最新心率”只来自最近一次合法 Heart Rate Measurement notification；OSC 每秒发送时必须读取当时最新且 fresh 的 HeartRateSnapshot。

## 蓝牙扫描和自动重连

启动后：

1. 加载 settings。
2. 如果 last_device_id 存在，进入优先重连模式。
3. 蓝牙可用时开始扫描。
4. 扫描结果持续更新设备列表。
5. 如果发现 last_device_id 对应设备，自动连接。
6. 如果发现不了，继续扫描，不报错，只提示“正在寻找上次连接设备”。
7. 自动连接只负责读取心率，不自动开始 OSC 上报。

蓝牙状态监听：

- 应用运行期间要持续监听或周期性检测 BLE adapter 状态。
- 如果用户在应用打开后开启蓝牙，UI 状态要更新，并自动开始扫描设备。
- 如果用户在应用打开后关闭蓝牙，要停止扫描、断开当前设备、停止 OSC 上报，并提示用户蓝牙已关闭。
- adapter 状态检测失败不能 panic，要转成 UI 错误和日志。

设备列表规则：

- 未上报时允许扫描和切换设备。
- 上报中停止扫描。
- 上报中禁止切换设备。
- 上报中蓝牙断开时，立即停止上报、清理连接状态、提示用户。

设备 ID 注意事项：

- macOS / Windows 的 BLE peripheral id 可能表现不同。
- 保存 last_device_id，同时保存 last_device_name。
- 自动重连优先按 id 匹配，必要时可 fallback 到 name 匹配，但 name 匹配要避免误连，UI 日志需要明确说明。

## OSC 上报

OSC 使用 UDP。

发送内容：

~~~text
address: settings.osc_path
args: [OscType::Int(bpm)]
~~~

上报流程：

1. 用户点击“发送心率”。
2. 校验当前配置必须 Clean。
3. 校验当前设备已连接。
4. 校验当前心率 fresh。
5. 创建 UDP socket。
6. report 状态变为 Starting。
7. 启动每秒 tick 的上报任务。
8. 每秒读取 latest_heart_rate 的最新快照。
9. 用 rosc 编码 OSC message。
10. send_to 到 host:port。
11. 发送成功后失败计数归零。
12. 发送失败时失败计数 +1，日志和 UI 显示错误。
13. 连续失败 10 次后自动停止上报，report 状态回到 Idle 或 Failed 后回 Idle。
14. 如果当前心率不是 fresh，本 tick 不发送 OSC，不复用旧心率。
15. 如果心率连续 stale 超过超时时间，自动停止上报并提示用户“心率数据已过期，请检查设备连接”。

注意：

- OSC over UDP 无 ACK。
- “网络失败”只能判断本地 socket / DNS / send_to 错误。
- 远端没有收到但 UDP send 成功，应用无法可靠感知。
- 10 次失败重试只针对 OSC send_to / socket / DNS 等网络发送错误。
- 心率 stale、设备断开、蓝牙关闭不是网络失败，不能套用 10 次网络重试逻辑。
- 任何情况下都不能发送 stale 心率值。

按钮状态：

| 状态 | 按钮文案 | 是否可点击 |
|---|---|---|
| Idle 且可发送 | 发送心率 | 可点击 |
| Idle 但配置 Dirty | 请先保存配置 | 不可点击 |
| Idle 但无有效心率 | 等待心率 | 不可点击 |
| Starting | 正在启动... | 不可点击 |
| Reporting | 取消发送 | 可点击 |
| Stopping | 正在取消... | 不可点击 |

## keep alive 防熄屏

生命周期：

- 应用启动完成后启动 keep alive 任务，应用退出时停止 keep alive 任务。
- keep alive 任务失败不能影响 BLE / OSC 主流程，但必须在日志和 UI 中提示。
- 如果后续要改为“仅连接或上报期间防熄屏”，必须同时修改 macOS 和 Windows 行为，保持两端生命周期一致。

macOS：

- 使用 caffeinate -dimsu -t 600。
- 每 10 分钟启动一个新的 caffeinate 进程。
- 新进程启动前清理旧进程句柄。
- 应用正常退出时 kill 当前 caffeinate。
- 如果应用被强制关闭，caffeinate 最多 10 分钟后自动退出。

Windows：

- 使用 WinAPI SetThreadExecutionState。
- 应用启动完成后设置：

~~~text
ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
~~~

- 应用退出时恢复：

~~~text
ES_CONTINUOUS
~~~

## 优雅退出

退出时必须统一走 shutdown 流程。

顺序：

1. UI 标记为 shutting_down，禁止新操作。
2. 取消 OSC 上报任务。
3. 停止 keep alive。
4. 停止 BLE 扫描。
5. 取消 heart rate notification subscription。
6. 主动断开 BLE 设备。
7. 等待后台任务结束，设置超时兜底。
8. flush 日志。
9. 退出窗口。

退出 edge case：

| 场景 | 处理 |
|---|---|
| 修改配置时退出 | 不保存 Dirty 配置，下次启动仍使用上次保存值 |
| 保存配置中退出 | 保存操作要么成功，要么失败提示；不要留下半截状态 |
| 连接设备后退出 | 取消订阅并主动断开 |
| 上报中退出 | 先停止上报任务，再释放 UDP socket |
| 蓝牙断开同时退出 | shutdown 流程要幂等，重复停止不报错 |
| 用户强杀 | 下次启动从持久化 settings 恢复，不依赖上次内存状态 |

## 日志和错误提示

窗口底部显示可读日志。

日志要求：

- 使用 ring buffer，避免无限增长。
- 默认保留最近 300 到 1000 行。
- 日志有级别：info / warn / error。
- 用户可见文案必须直接说明发生了什么和下一步。

示例：

~~~text
[info] 蓝牙已打开，开始搜索设备。
[info] 发现设备：Mi Band 8。
[info] 正在连接设备：Mi Band 8。
[error] 该设备不支持标准 Heart Rate Service，无法读取心率。
[warn] OSC 发送失败 3/10：无法解析 host。
[info] 已停止上报。
~~~

错误处理原则：

- 后台任务错误不能 panic。
- 所有错误转成 AppEvent::Log 或 AppEvent::... 更新 UI。
- 用户操作失败必须恢复按钮可点击状态。
- 连接、扫描、上报、保存都要防重复点击。

## UI 布局

单窗口即可。

建议布局：

~~~text
顶部：应用标题 + 蓝牙状态 + 上报状态

中部左侧：
  - 当前设备状态
  - 设备列表
  - 连接 / 断开按钮

中部右侧：
  - 大号心率数字
  - 心率 fresh / stale 状态
  - 发送心率 / 取消发送按钮

配置区域：
  - OSC host
  - OSC port
  - OSC path
  - 保存配置
  - 取消修改
  - 配置校验错误

底部：
  - 日志窗口
~~~

视觉规则：

- 未连接设备：显示“未连接设备，请打开蓝牙并选择设备”。
- 蓝牙关闭：明确显示“蓝牙不可用或未打开”。
- fresh 心率：红色。
- stale / 断开状态心率：灰色。
- 上报中：禁止修改设备，停止扫描。
- 配置 Dirty：发送按钮不可用，并提示“请先保存或取消配置修改”。

## 打包和平台细节

### Terminal 窗口控制

必须明确区分“裸二进制文件”和“面向用户启动入口”。

Windows：

- 用户启动入口必须是 release 构建出的 GUI subsystem .exe。
- release 构建必须设置：

~~~rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
~~~

- 这样 Windows 双击启动时不会出现 terminal / console 窗口。
- debug 构建可以保留 console，方便开发阶段看日志。
- 不要通过 .bat、powershell 脚本或命令行 wrapper 启动正式版应用。

macOS：

- 用户点击启动入口必须是 .app bundle。
- 不要要求用户双击裸 Unix executable；macOS Finder 双击裸可执行文件通常会拉起 Terminal。
- .app bundle 内部可以包含 Rust 编译出来的 binary，但用户看到和启动的是 .app。
- 点击 .app 启动时不会出现黑色 terminal。
- 命令行启动能力可以额外保留，用户从 Terminal 主动运行 binary 时 Terminal 本来就存在，这不属于异常弹窗。
- Info.plist 需要包含蓝牙权限说明，否则 BLE 扫描 / 连接可能受权限影响。

### 平台打包细节

Windows：

- 产物为可直接启动的 .exe。
- 防熄屏使用 windows crate 调 WinAPI。

macOS：

- 打包为 .app。
- Info.plist 需要蓝牙权限说明：

~~~xml
<key>NSBluetoothAlwaysUsageDescription</key>
<string>需要通过蓝牙读取心率设备数据。</string>
~~~

- 点击 .app 启动不出现 terminal。
- 也可以保留 CLI binary，允许命令行启动。
- keep alive 使用 caffeinate。

构建工具：

- 优先使用 cargo-packager 或 cargo-bundle 生成桌面产物。
- CI 可用 GitHub Actions 分别在 Windows 和 macOS runner 构建。

## 验收标准

功能验收：

- Windows 可启动 .exe，无 terminal。
- macOS 可点击启动 .app，无 terminal。
- APP 能显示蓝牙状态。
- 应用运行期间蓝牙从关闭变为开启时，会自动开始扫描；从开启变为关闭时，会停止扫描、断开设备、停止上报并提示用户。
- 蓝牙开启时能持续扫描并刷新设备列表。
- 用户点击设备后能连接。
- 不支持标准心率服务的设备会显示明确错误。
- 支持标准心率服务但长时间没有上报合法心率值的设备，会显示明确错误或等待提示，且不能开始上报。
- 支持标准心率服务的设备能持续更新心率。
- 心率 fresh 时红色显示，stale 或断开时灰色显示。
- 心率 stale 时不会发送旧心率值；上报中连续 stale 超时会自动停止上报。
- OSC host / port / path 可编辑、校验、保存、取消。
- 配置持久化文件固定为 settings.json。
- 配置 Dirty 时不能开始上报。
- 上报时每秒发送一次最新心率。
- 连续 10 次发送失败后自动停止上报。
- OSC 发送失败 10 次重试只适用于网络发送错误，不适用于心率 stale、设备断开、蓝牙关闭。
- 上报中按钮状态正确，不能重复点击。
- 上报中不能更换蓝牙设备，不能扫描新设备。
- 蓝牙断开时自动停止上报并清理状态。
- 下次启动会优先查找并自动连接上次设备，但不会自动开始上报。
- 用户主动点击设备并成功读取标准心率后，会持久化为下次优先自动连接的设备。
- keep alive 在应用启动后生效，退出时清理；macOS 强杀后 caffeinate 最多 10 分钟自动退出。
- 日志显示关键操作和错误。
- 退出时不会留下错误状态，下次启动配置正常。

工程验收：

- 代码没有 Electron / WebView 依赖。
- GUI、BLE、OSC、配置、keep alive、日志职责分离。
- 后台任务均可取消。
- 没有 unwrap / expect 造成用户路径 panic。
- 所有用户操作都有 loading / disabled 防重复点击。
- 配置保存不依赖未确认的 draft。
- 配置保存失败不能留下半截 settings.json。
- 平台差异通过 cfg 拆分，不在业务逻辑中散落大量条件判断。
