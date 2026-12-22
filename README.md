# 键盘录入模拟器 · keyboard-typer（Rust 版）

[![CI](https://github.com/ycnaFancy/keyboard-typer/actions/workflows/ci.yml/badge.svg)](https://github.com/ycnaFancy/keyboard-typer/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ycnaFancy/keyboard-typer?display_name=tag)](https://github.com/ycnaFancy/keyboard-typer/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.85%2B%20%C2%B7%20edition%202024-orange.svg)](Cargo.toml)

> 把一段文本按你设定的节奏，逐字「敲」进任意 Windows 输入框。

这是原 Python 版（tkinter + ctypes，3.2.0）的 **Rust 重写版 4.0.0**：界面改用 `egui`/`eframe`（OpenGL），录入引擎、按键标记解析、逐行模式、断点续录、目标窗口锁定等行为与原版一一对应，单文件 exe 约 8 MB。

不是剪贴板粘贴，而是通过 `SendInput` 逐字符模拟真实键盘事件——对只接受键盘输入、屏蔽粘贴的窗口同样有效。

![主界面](docs/screenshots/main.png)

| 击键预览 | 录入完成 |
| --- | --- |
| ![击键预览](docs/screenshots/preview.png) | ![录入完成](docs/screenshots/complete.png) |

**典型场景**：向网页表单、考试/测评系统、ERP、远程桌面批量录入数据；录屏演示时模拟真人打字；把清单、日志、话术按节奏输入到其他软件。

---

## 功能特性

| 能力 | 说明 |
| --- | --- |
| 逐字模拟输入 | 基于 Win32 `SendInput`，与真实键盘事件同源，不依赖剪贴板 |
| 绕过输入法 | 用 `KEYEVENTF_UNICODE` 直接投递字符，中英文混排、符号、emoji 都不会被输入法拦截 |
| 真实按键模式 | 关闭「绕过输入法」后改用 `VkKeyScanW` 翻译虚拟键，适配只认真实按键的窗口 |
| 节奏可调 | 每字间隔、回车间隔、重复次数、倒计时均可设置，最小可到 0 ms |
| 目标窗口锁定 | 倒计时结束时记住目标进程；录入中切到别的程序自动暂停，状态栏提示切到了哪里，切回并按 F7 继续 |
| 断点续录 | 停止或中断后可从下一个击键继续，已输入的部分不会重复；改过正文或参数则从头开始 |
| 规模可见 | 参数区实时显示「共 N 字 · 预计 M 分 S 秒」；正文超过 20 万字直接拒绝，预计击键超过 200 万次先确认 |
| 失败可控 | 单个按键完全没投递时自动重试 2 次；只投递了一部分则立即停止并说明，避免重复输入或留下按住的修饰键 |
| 权限预检 | 目标以更高权限运行时提前提示，并可一键「以管理员身份重启」本程序 |
| 全流程可控 | 开始前可调倒计时（0–30 秒，默认 5 秒），运行中可暂停 / 继续 / 停止，状态栏显示进度与剩余时间 |
| 全局热键 | `F6` 开始、`F7` 暂停/继续、`ESC` 停止，无需切回主窗口 |
| 按键标记 | 可选开启：用 `{TAB}`、`{CTRL+A}`、`{WAIT 500}` 把按键与等待混进文本；默认关闭，可先预览再执行 |
| 逐行批量 | 「整段 / 逐行」一键切换：逐行可设行尾动作与行间间隔，空行与 `#` 注释自动跳过，适合批量填表 |
| 桌面吉祥物 | 右上角 Clawd / Deepy 两只像素小宠物随录入状态换表情，点一下有互动动画；可在设置里切换或关闭后重开 |
| 设置自动保存 | 参数与吉祥物偏好保存在 `%APPDATA%\keyboard-typer\settings.json`（或 `KEYBOARD_TYPER_DATA_DIR` 指定目录），防抖 300 ms 落盘，损坏自动恢复默认 |
| 文本编辑 | 等宽字体、右键菜单（撤销 / 重做 / 剪切 / 复制 / 粘贴 / 全选 / 清空）、`Ctrl+Z` / `Ctrl+Y` 撤销重做、录入中只读 |

---

## 快速开始

### 方式一：下载可执行文件

1. 打开 [Releases](https://github.com/ycnaFancy/keyboard-typer/releases) 下载最新的 `keyboard-typer.exe`。
2. 双击运行。若出现 SmartScreen 提示，选择「更多信息 → 仍要运行」。
3. 在文本框粘贴内容 → 调整间隔与倒计时 → 点「开始录入 (F6)」→ 在倒计时内切到目标输入框并点好光标。

### 方式二：从源码运行

需要 Windows 10 / 11 与 Rust 1.85 及以上（edition 2024）。

```bash
git clone https://github.com/ycnaFancy/keyboard-typer.git
cd keyboard-typer
cargo run --release          # 启动图形界面
cargo build --release        # 产物：target/release/keyboard-typer.exe
```

命令行参数：

| 参数 | 作用 |
| --- | --- |
| （无） | 打开图形界面 |
| `-V` / `--version` | 打印版本号，如 `keyboard-typer 4.0.0` |
| `-h` / `--help` | 打印用法 |

其它参数会打印错误与用法并以退出码 2 结束。

---

## 使用说明

界面自上而下分为：**标题与吉祥物 → 使用说明（可折叠）→ 参数区 → 操作区（按钮 / 状态 / 倒计时）→ 文本编辑区**。

| 参数 | 默认值 | 取值范围 | 说明 |
| --- | --- | --- | --- |
| 每字间隔 | 50 ms | 0 – 2000 | 两个字符之间的等待时间；太快可能被目标程序丢字 |
| 回车间隔 | 150 ms | 0 – 5000 | 换行与轮次之间的等待时间 |
| 重复次数 | 1 | 1 – 9999 | 整段内容重复录入的次数，轮次之间自动补一个回车 |
| 倒计时 | 5 秒 | 0 – 30 | 点开始后留给你切换窗口的时间；0 表示立刻开始 |
| 绕过输入法 | 开启 | 开 / 关 | 开启时用 Unicode 注入；关闭时发送真实虚拟键序列 |
| 解析按键标记 | 关闭 | 开 / 关 | 开启后 `{TAB}`、`{CTRL+A}`、`{WAIT 500}` 会变成真实按键与等待；关闭时花括号按普通字符输入 |
| 锁定目标窗口 | 开启 | 开 / 关 | 倒计时结束时记住前台进程；录入中前台不属于该进程则自动暂停 |
| 录入模式 | 整段 | 整段 / 逐行 | 逐行时正文按行拆分，每行单独执行，可加行尾动作与行间等待 |
| 行尾动作 | 无 | 无 / 回车 / Tab / F5 / Esc / End | 逐行模式下每行结束时发送；最后一行默认不发送 |
| 行间间隔 | 0 ms | 0 – 60000 | 逐行模式下两行之间的等待时间 |
| 末行也执行 | 关闭 | 开 / 关 | 让最后一行同样发送行尾动作 |
| 跳过空行 / 跳过 # 注释 | 开启 | 开 / 关 | 逐行时忽略空行与 `#` 开头的行 |

数值参数框支持直接键入或拖动微调；非法输入（空、负数、超范围）在失焦时回退到默认值。

| 快捷键 | 作用 |
| --- | --- |
| `F6` | 开始录入（主窗口不在前台时只更新状态栏与倒计时行，不弹框打扰目标窗口） |
| `F7` | 暂停 / 继续；因切窗自动暂停时，先切回目标窗口再按 |
| `ESC` | 停止录入（不会关闭程序），停止后可从断点继续 |
| `Ctrl+Z` / `Ctrl+Y` | 编辑区撤销 / 重做（`Ctrl+Shift+Z` 也可重做） |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | 复制 / 剪切 / 粘贴 / 全选（编辑区聚焦时） |

几个细节：

- 文本中的 `\r\n`、`\n`、`\r` 都按一次回车处理，不会产生双换行。
- 重复录入时，若正文本身以换行结尾，轮次之间不再额外补回车，避免多出空行。
- 倒计时期间「暂停」不可用——此时还没开始发送按键。
- 录入期间切到别的程序会自动暂停，并在状态栏与倒计时行提示；切回目标窗口后按 F7 继续。同一个程序的对话框、UWP 重新挂载不会被误判成切窗。
- 点「开始录入」后如果没切窗（前台还是本程序），倒计时结束会直接中止并提示，不会把正文敲进自己的输入框。
- 目标以更高权限运行时，倒计时结束后立即提示，状态栏下方出现提示条，可点「以管理员身份重启」或「暂不重启」。
- 停止、中断或权限拦截后，若已输入了一部分，界面下方会出现「从第 N 个击键继续（共 M）」按钮；改动正文或任意参数会让这个按钮消失。
- 录入期间源文本只读、「清空文本」禁用，避免录到一半内容被改掉。
- 参数区实时显示 `共 120 字 · 预计 10 秒`，正文或参数改动后防抖 250 ms 刷新；开启解析后改为显示 `共 N 个动作`。
- 状态栏会显示 `录入中… 120/540 · 约剩 6 秒` 这样的进度，完成或停止后自动换成结果（完成时如 `完成（共 540 次击键）`；被手动停止时显示 `已停止`，下方出现断点续录按钮）。
- 「恢复默认设置」把参数恢复为默认值（不影响正文与吉祥物选择）；如果已经是默认值会提示「当前参数就是默认值，无需恢复」。
- 「清空文本」在正文超过 200 字时会先弹确认框。

---

## 高级用法：按键标记

参数区的「解析按键标记」默认关闭；勾选后，正文里的花括号会被解释成真实按键与等待，其余字符照常逐字输入。

### 语法表

| 写法 | 作用 |
| --- | --- |
| `{TAB}` / `{ENTER}` / `{ESC}` | 单个按键；名字不区分大小写，空格、下划线、连字符都会被忽略 |
| `{CTRL+A}` / `{CTRL+ALT+DEL}` | 组合键；修饰键支持 `CTRL` / `ALT` / `SHIFT` / `WIN`，可叠加，顺序随意 |
| `{TAB 3}` / `{CTRL+A 2}` | 重复 1–100 次；键名与次数之间用空格分隔 |
| `{WAIT 500}` | 等待 500 毫秒（0–60000） |
| `{{` / `}}` | 字面量 `{` / `}` |
| `{回车}` `{制表}` `{退格}` `{删除}` `{上}` `{下}` `{左}` `{右}` `{空格}` | 中文别名，也可以作组合键的主键，如 `{CTRL+回车}` |

### 支持的键名

| 类别 | 可用写法 |
| --- | --- |
| 编辑键 | `TAB` `ENTER` `ESC` `SPACE` `BACKSPACE` `DELETE` `INSERT` `HOME` `END` `PAGEUP` `PAGEDOWN` |
| 方向键 | `UP` `DOWN` `LEFT` `RIGHT` |
| 字母 / 数字 | `A`–`Z`、`0`–`9` |
| 功能键 | `F1`–`F24` |
| 修饰键 | `CTRL` `ALT` `SHIFT` `WIN`（右 Win 为 `RWIN`） |
| 常见别名 | `RETURN` `ESCAPE` `DEL` `INS` `PGUP` `PGDN` `CONTROL` `MENU` `SPACEBAR` `BACK` |

### 五个常见用法

1. **Tab 跳字段**：`姓名{TAB}电话{TAB}地址` —— 每填完一个字段自动跳到下一个输入框。
2. **Ctrl+A 覆盖**：先 `{CTRL+A}` 全选，再输入新内容，适合整体替换已有文本。
3. **退格清理**：`{BACKSPACE 3}` 先删掉目标框里残留的三个字符，再开始录入。
4. **等待页面加载**：`{WAIT 800}` 放在两次输入之间，给网页表单或远程桌面留出响应时间。
5. **组合键**：`{CTRL+SHIFT+END}` 选中到文末；`{ALT+F4}` 之类会直接影响窗口的组合键请谨慎使用。

使用前建议点「预览击键」：弹窗列出前 300 个动作（`文本 "a"` / `按键 Ctrl+A` / `等待 500 ms`）、无法识别的标记、总动作数与预计耗时；超出部分会提示已截断。

写法与限制：

- 标记内部不做嵌套：`{TAB{ENTER}}` 整段按原文输入；`{{{TAB}}}` 才是「`{` + Tab + `}`」。
- 无法识别、越界或没闭合的标记不会被丢弃，而是原样输入；开始前会弹确认框列出前 5 条，可以取消。
- 未开启解析却检测到标记时，文本框下方会提示「检测到 N 个按键标记，当前按原样输入」。
- JSON、代码这类含大量花括号的正文，开启解析会触发一堆提示；除非确实要用标记，建议保持关闭。
- 预览始终按「解析开启」展示；面板顶部会注明当前开关状态，避免和实际录入混淆。

---

## 逐行批量录入

参数区把「模式」切到「逐行」后，正文按行拆开、每行单独执行；空行与 `#` 开头的行默认跳过。适合一次填多行表单、批量录入清单。

| 选项 | 说明 |
| --- | --- |
| 行尾动作 | 每行结束时发送的按键：无 / 回车 / Tab / F5 / Esc / End |
| 间隔(ms) | 两行之间的等待，0–60000 毫秒 |
| 末行也执行 | 让最后一行同样发送行尾动作 |
| 跳过空行 / 跳过 # 注释 | 默认开启；关掉后这些行也会照常录入 |

例如每行一条记录、行尾回车提交，可以这样写（最后一行不按回车，避免多出一条空记录）：

```text
张三 138****0000 北京
李四 139****0000 上海
王五 137****0000 广州
```

同一行里要跳到下一个输入框，继续用 `{TAB}`：`张三{TAB}138****0000{TAB}北京`。

几个细节：

- 逐行模式**始终解析**按键标记（不受「解析按键标记」开关影响），`{WAIT 500}` 也可以写在行里。
- 倒计时行会显示 `第 3/12 行`；进度与剩余时间按动作总数计算，参数区显示 `N 行 / M 个动作`。
- 「N 行」只统计实际执行的行，被跳过的空行与注释不占号；标记提示里的行号则是原文行号。
- 断点续录照常可用：断点记录的是动作下标，续录时从断点所在的那一行继续。
- 「重复次数」会把整批内容重复多轮，轮次之间补一个回车；行号只在第一轮显示。
- 「预览击键」按逐行模式展示，面板顶部写明 `逐行模式 · 行尾动作：… · 共 N 行`。

---

## 工作原理

```text
正文 ──► settings::prepare_job（校验长度 / 解析标记 / 生成动作表）
              │
              ▼
   Engine（后台线程，按节奏调度 Step 程序，经 EventBus 向界面回报）
              ├─ Text(ch) ──► KeyboardBackend::send_char()   逐字符注入
              ├─ Key{vk,mods,repeat} ──► send_key()          可带修饰键、可重复
              └─ Wait(ms) ──► 只等待，不产生任何按键
              ▼
     Win32 SendInput(user32.dll) ──► 当前前台窗口
```

- **引擎与界面解耦**：`Engine` 只依赖 `KeyboardBackend` 与 `WindowProbe` 两个 trait，单测里注入假后端即可验证节奏、重试、暂停、锁窗、续录等全部逻辑。
- **线程模型**：所有按键由后台线程发送；后台只把 `Event` 推进无锁 `EventBus` 队列，界面线程每帧批量取出（进度事件只保留最新一条），再驱动 egui 重绘。
- **热键**：用 `GetAsyncKeyState` 每 30 ms 轮询做按下沿检测，不注册系统热键，因此不会抢占其它程序的热键；窗口失焦期间热键仍然有效。
- **界面**：`eframe`/`egui` 0.38 立即模式 GUI（glow / OpenGL 后端），微软雅黑 + Consolas 等宽字体；吉祥物帧为内嵌 PNG 资源；主题配色集中在 `src/ui/theme.rs`。
- **持久化**：`serde_json` 写临时文件后原子改名；写入防抖 300 ms；文件损坏时改名为 `.bak` 并恢复默认值。

---

## 项目结构

```text
keyboard-typer-rs/
├── Cargo.toml / Cargo.lock     # 依赖与发布配置（opt-level="s"、thin LTO、strip）
├── build.rs                    # Windows 图标与版本资源（winresource）
├── assets/                     # app.ico 与吉祥物 PNG 帧
├── src/
│   ├── lib.rs                  # 库入口，二进制与测试共用
│   ├── main.rs                 # 命令行入口：-V/--help、图标解析、启动 eframe
│   ├── constants.rs            # 默认值、范围、文案、虚拟键码、配色常量
│   ├── model.rs                # Step / TypingJob / LineProgram、程序展开与计数
│   ├── keymap.rs               # 键名 ↔ Win32 虚拟键码
│   ├── script.rs               # 按键标记解析 {TAB} {CTRL+A} {WAIT 500}
│   ├── settings.rs             # TypingSettings、校验、prepare_job、断点匹配
│   ├── preview.rs              # 击键预览数据与耗时估算
│   ├── events.rs               # Event 与 EventBus
│   ├── backend.rs              # KeyboardBackend / WindowProbe trait 与权限比较
│   ├── engine.rs               # 录入引擎：倒计时、重试、暂停、锁窗、断点续录
│   ├── win32_input.rs          # SendInput / VkKeyScanW 封装（唯一注入层）
│   ├── win32_window.rs         # 前台窗口 / 进程 ID / 完整性级别 / 管理员重启
│   ├── hotkeys.rs              # 全局热键轮询与边沿检测
│   ├── persist.rs              # 设置文件读写与防抖
│   ├── app.rs                  # App 状态机与 eframe::App 实现
│   └── ui/                     # theme / mascot / panels / dialogs
├── docs/screenshots/           # README 截图
├── .github/workflows/          # CI 与 Release
├── CHANGELOG.md
└── LICENSE
```

模块内自带单元测试（`cargo test` 共 87 个，不依赖 Windows API 或 GUI）。

---

## 开发

```bash
cargo check
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
cargo test --all-targets          # 87 个单元测试
cargo build --release             # target/release/keyboard-typer.exe
```

CI 在 `windows-latest` 上跑 fmt 检查 / clippy（`-D warnings`）/ 测试 / release 构建，并上传 Windows exe 产物。程序与链接依赖仅支持 Windows，Linux 不参与编译。

### 版本与发布

- 版本号唯一来源：`Cargo.toml` 的 `version`；运行时以 `CARGO_PKG_VERSION` 注入标题、页面与 `--version`。
- 发布流程：改版本 → 补 `CHANGELOG.md` → 提交 → 打 `vX.Y.Z` tag 并推送，`.github/workflows/release.yml` 自动构建、生成 SHA256 并挂到 Release。

---

## 兼容性与已知限制

- **仅支持 Windows 10 / 11**：核心依赖 `SendInput`、`VkKeyScanW`、`GetAsyncKeyState` 与窗口查询 API。非 Windows 平台只能编译，无法录入。
- **权限边界（UIPI）**：无法向以管理员身份运行的窗口注入按键。程序会在倒计时结束时预检，直接提示并可「以管理员身份重启」。
- **切窗暂停按进程判断**：同一个程序里的不同输入框无法区分；只要前台还属于目标进程，录入就会继续。
- **断点只在内存里**：停止后可以续录，但关闭程序后断点即丢失（不落盘、不记录正文）。
- **预计耗时是估算**：按设定的间隔线性外推，和实际速度可能有偏差——系统计时精度、目标程序卡顿、重试都会让实际更慢，小间隔时尤其明显。
- **停止只保证「不再发送」**：小间隔高速录入时按 ESC，已经进入系统输入队列的按键仍会陆续落到目标窗口（实测 0 ms 下约 0.5–1 秒内排空）。这是 `SendInput` 的固有行为，无法撤回。
- **不适用场景**：UAC 安全桌面、锁屏界面、部分带反作弊的游戏、某些远程桌面/虚拟机的特殊输入通道。
- **真实按键模式的限制**：需要 `Ctrl` / `Alt` 组合才能打出的字符会自动回退为 Unicode 注入。
- **不模拟鼠标**，只发键盘事件。
- **需要可用的 OpenGL 驱动**：界面走 glow（OpenGL）；极老的显卡或仅远程会话无 GPU 加速的环境可能无法创建窗口，此时会弹出错误提示。

---

## 常见问题

**点了开始却没有任何输入？**
确认倒计时结束后光标确实位于目标输入框内；确认目标程序不是管理员权限；尝试关闭「绕过输入法」改用真实按键模式。

**为什么录到一半自己停了？**
你切到了别的程序（按进程判断）。切回目标窗口后按 F7 继续；如果不想锁定目标窗口，可以取消勾选「锁定目标窗口」。

**「从第 N 个击键继续」按钮不见了？**
改动正文或任意参数都会让断点失效——续录只对「同一段正文、同一组参数」有效。

**中文/特殊符号输出异常？**
保持「绕过输入法」开启。关闭后字符会走键盘布局翻译，布局不匹配时可能出错。

**设置文件在哪？**
默认 `%APPDATA%\keyboard-typer\settings.json`；设置环境变量 `KEYBOARD_TYPER_DATA_DIR` 可改目录。删除该文件即可回到初始状态。

**exe 被杀软拦截怎么办？**
从 Releases 下载并核对 `SHA256SUMS.txt`，或直接从源码 `cargo run --release`。

---

## 许可证

本项目以 [MIT License](LICENSE) 开源，Copyright © 2026 Biana_Zheshe。

## English

**keyboard-typer** is a tiny Windows-only desktop utility that types a block of text into any focused window, one character at a time, with configurable per-character delay, newline delay and repeat count. This repository is the Rust rewrite (4.0.0) of the original Python/tkinter app: same behavior, new egui UI, single ~8 MB exe.

- Built on Win32 `SendInput`; the typing path never uses the clipboard.
- IME bypass via `KEYEVENTF_UNICODE` (default) or real virtual-key mode via `VkKeyScanW`.
- Locks onto the target process when the countdown ends; switching to another app pauses typing automatically, switch back and press `F7` to continue. Stopped runs can be resumed from the breakpoint.
- Hotkeys: `F6` start, `F7` pause/resume, `ESC` stop. Countdown configurable (0–30 s, default 5 s); status bar shows progress and ETA.
- Optional key markers (`{TAB}`, `{CTRL+A}`, `{WAIT 500}`), per-line batch mode, live keystroke preview, two pixel mascots.
- Requires Windows 10/11; build with Rust 1.85+ (edition 2024) via `cargo build --release`. Licensed under MIT.
