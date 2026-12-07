<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/misen-logo-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/misen-logo-light.svg" />
  <img alt="Misen" src="docs/assets/brand/misen-logo-light.svg" width="300" />
</picture>

<br />

**纯 Rust 打造的 AI 原生无头 3D 白模预演与多通道 AI 视频控制引擎。**

*15 行声明式影视分镜脚本，秒级同步输出 `clay`、`depth`、`normal`、`pose` 四通道视频 —— 8.4 MB 单二进制，零 Blender 依赖。*

[![CI](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml/badge.svg)](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/misen-3d.svg?logo=npm)](https://www.npmjs.com/package/misen-3d)
[![Rust](https://img.shields.io/badge/rust-1.82%2B-orange.svg?logo=rust)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#开源协议)
[![Binary Size](https://img.shields.io/badge/single%20binary-8.36%20MB-brightgreen.svg)](#性能基线)
[![Rendering](https://img.shields.io/badge/backend-wgpu%20(Vulkan%2FMetal%2FDX12)-purple.svg)](https://wgpu.rs)

[English](README.md) · **简体中文**

<br />

<img src="docs/assets/misen_4pass_demo.gif" alt="Misen 四通道同步渲染：clay、depth、normal、pose" width="840" />

<sub><b>单 Pass GPU MRT 同步输出</b>（来自 <code>examples/baduanjin_24s.misen</code>）— 左上：白瓷影棚 <code>clay</code> · 右上：ControlNet <code>depth</code> · 左下：世界法线 <code>normal</code> · 右下：OpenPose <code>pose</code></sub>

</div>

---

## Misen 是什么？

得名于电影场面调度术语 *mise-en-scène*，**Misen** 用一个轻量、确定性的纯 Rust + `wgpu` 命令行引擎替代笨重的无头 Blender 管线，专为 **AI 导演 Agent** 与 **图生/视频生视频 ControlNet 工作流**（可灵 Kling、即梦 Jimeng、Wan、ComfyUI 等）而设计。

无需编写脆弱的 500 行 `bpy` 脚本，也无需维护 1 GB+ 容器；人类和 LLM 只需编写简洁的 **`.misen`** 声明式管道脚本：

```misen
# 1. 无缝影棚弧面墙 + 伦勃朗布光
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)

# 2. 内置 53 骨 CC0 白瓷纤细女性 BJD 人偶 + 表现力手型
hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | act("baduanjin", dur=14.2, root=in_place, hand_pose=dance)

# 3. 多机位运镜与自动剪辑（自动防越轴校验）
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=11.4) | fade_in(0.5)
shot2 = cam(lens=76) | orbit(hero.chest,   r=4.1, yaw=6..24, h=1.34) | cut(dur=2.8)  | fade_out(0.5)
```

随后只需一行命令即可完成分镜体检、极速审片并同步渲染四路控制视频：

```bash
# 1. 零渲染 CPU 导演体检（< 5ms）：构图在画率、切头检测、脚底穿地、180° 越轴跳切
misen check examples/baduanjin_24s.misen --strict

# 2. 极速输出 3×3 关键帧审片联系表（~140ms）
misen render examples/baduanjin_24s.misen --sheet preview.png --size 960x540

# 3. 单 Pass 同步导出 720p H.264 四通道视频（clay + depth + normal + pose）
misen render examples/baduanjin_24s.misen -o output/ --passes clay,depth,normal,pose --size 1280x720 --fps 30
```

---

## 核心特性

- **零依赖 8.36 MB 单二进制** —— 内嵌两套 CC0 53 骨精雕白模人偶（`male` 与 `female`）、12 段原生战斗/移动动画与完整 24 秒八段锦。无需 Blender、Python 或任何外部资产包即可开箱出片。
- **影棚级 4× MSAA 无头多通道渲染** —— `Rgba16Float` HDR、2048px 16-tap 泊松柔光软影、12-tap SSAO、脚底解析接触影与无缝水平弧面背景墙（`cyclorama`），单次 GPU Pass 同步输出 `clay`、`depth`、`normal`、`pose`。
- **原生为 AI Agent 设计** —— 自带官方 [`SKILL.md`](skills/misen/SKILL.md)、零幻觉形式化 [GBNF 约束文法](grammar/misen_pipe.gbnf)（`misen spec --gbnf`）、`< 5ms` JSON 构图/越轴诊断（`misen check --json`）以及 `~140ms` 3×3 审片联系表。
- **开箱即用的自然动作与细节** —— 内置 5 种表现力手型预设 `hand_pose`（`relaxed`、`dance`、`fist`、`sword_finger`、`open`）、预计算 **2-Bone 腿部 IK 脚底锁地**消除滑步、本地空间 TRS SLERP 丝滑转场以及双手持握武器 IK。
- **纯 CPU 导出 `.glb`** —— 无需初始化 GPU 即可烘焙带蒙皮动画与相机的标准 `.glb`（`--glb out.glb`），无缝交接 Blender、Unreal 或 Three.js。

---

## 分镜审片联系表预览（`~150 ms`）

<div align="center">
<img src="docs/assets/contact_sheet_demo.jpg" alt="Misen 窄巷双人对决 3x3 分镜联系表" width="840" />

<sub><code>misen render examples/alley_duel.misen --sheet preview.png --size 960x540</code> — 窄巷双人对决调度（程序化 <code>box</code> 墙体、<code>male</code> vs <code>female</code>、<code>look_at</code> 视线追踪、53 骨原生持剑动画），Intel UHD 630 核显仅耗时 <b>151 ms</b>。</sub>
</div>

---

## 快速开始

### 通过 npm 零安装直接运行（推荐）

无需安装 Rust 工具链或 Blender，通过 `npx` 配合 heredoc 管道脚本即刻出图：

```bash
npx -y misen-3d render --strict --sheet preview.png --size 960x540 <<'EOF'
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)

hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)

shot1 = cam(lens=58)
      | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04)
      | cut(dur=4.8)
EOF
```

*（首次运行会自动从 GitHub Releases 下载并校验 SHA-256 对应的原生二进制，支持 macOS arm64/x64、Linux x64/arm64 与 Windows x64，并缓存到本地。也可以执行 `npm install -g misen-3d` 全局安装，同时提供 `misen` 与 `misen-3d` 命令。）*

### 下载预编译二进制

直接前往 [**GitHub Releases**](https://github.com/feifeifeimoon/misen/releases) 下载单文件压缩包。

### 从源码编译

- **Rust 1.82+**（`cargo`）
- 支持 Vulkan / Metal / DX12 的显卡（核显或无 GPU 软件回退均可运行；`--glb` 与 `check` 无需 GPU）
- **FFmpeg**（仅导出 `.mp4` 视频时需要；`--sheet` 联系表与 `--glb` 无需 FFmpeg）

```bash
git clone https://github.com/feifeifeimoon/misen.git
cd misen
cargo build --release
```

编译产物为单文件可执行程序 `target/release/misen`（Windows 下为 `target\release\misen.exe`）。

### CLI 命令速查

| 命令 | 说明 |
| :--- | :--- |
| `misen check [file\|-] [--strict] [--json] [--fps 30]` | 零渲染 `< 5ms` CPU FK 体检：在画率、切头帧、脚底穿地与 180° 越轴诊断（省略路径默认读 `stdin`） |
| `misen render [file\|-] --sheet <out.png> [--size 960x540]` | 渲染 3×3 关键帧分镜审片联系表（`~140ms`） |
| `misen render [file\|-] -o <dir> --passes clay,depth,normal,pose` | 单 Pass GPU MRT 多通道 H.264 MP4 同步导出（支持 `--size`、`--fps`、`--motion-blur`） |
| `misen render [file\|-] --glb <out.glb> [--fps 30]` | 纯 CPU 零 GPU 烘焙带动画与相机的 `.glb` |
| `misen assets [query] [--kind mannequin\|prop\|motion] [--json]` | 查询内置人偶、道具与动作清单 |
| `misen spec [--gbnf]` | 输出精简 DSL 语法手册或约束解码用 GBNF 文法 |

---

## 内置示例

[`examples/`](examples/) 目录下全部 5 个示例均可直接运行：

| 脚本 | 场景亮点 |
| :--- | :--- |
| [`examples/baduanjin_24s.misen`](examples/baduanjin_24s.misen) | 24 秒影棚八段锦展示（`female` BJD 白模、`hand_pose=dance` 兰花指、6 镜头全景/中近景剪辑） |
| [`examples/continuous_martial_long.misen`](examples/continuous_martial_long.misen) | 10.5 秒 CMU 120fps 真人光学动捕武术（`male`、2-Bone 腿部 IK 脚底锁地、变速飞踢） |
| [`examples/alley_duel.misen`](examples/alley_duel.misen) | 窄巷双人持剑对峙（`male` vs `female`、程序化 `box` 巷道、`look_at` 视线、`mirror=true`） |
| [`examples/real_sword_previz.misen`](examples/real_sword_previz.misen) | 53 骨武装搏斗预演（`Sword_Idle` → `Sword_Attack` → `Sword_Attack_RM`） |
| [`examples/spear_duel.misen`](examples/spear_duel.misen) | 双手长枪对决（副手 2-Bone 握持 IK、过肩镜头 OTS、摇臂变速、希区柯克 `dolly_zoom`） |

---

## DSL 与内置资产速览

- **人偶**（内嵌 CC0-1.0）：`male`（53 骨健美男性白模）、`female`（53 骨纤细女性 BJD 白模）、`capsule`（24 骨程序化胶囊骨架），或通过 `file://` 加载本地带骨骼 `.glb`。
- **动作**：12 段原生 53 骨动作（`Idle_Loop`、`Walk_Loop`、`Jog_Fwd_Loop`、`Sprint_Loop`、`Jump_Start`、`Jump_Loop`、`Jump_Land`、`Roll_RM`、`Sword_Idle`、`Sword_Attack`、`Sword_Attack_RM`、`Crouch_Idle_Loop`）、内置 24 秒 `baduanjin`、武术基础动作，以及通过 `file://` 导入本地 `.bvh`。
- **表现力手型**：`act(..., hand_pose=relaxed | dance | fist | sword_finger | open)`。
- **影视运镜**：`frame`（语义景别 `ews`/`ws`/`mls`/`ms`/`mcu`/`cu`/`ecu` + 三分法构图）、`static`、`track`/`follow`、`orbit`、`push`/`dolly`、`truck`、`crane`/`jib`、`pan`、`tilt`、`ots`、`dolly_zoom`、`whip`、`handheld`、`speed(a..b..c)`、`cut`、`fade_in`、`fade_out`。
- **关系调度与场景搭建**：`place(front_of=hero, dist=3.0)`、`face(hero)`、`look_at(hero)`、`equip("sword", hand=right, grip=one_hand|two_hand)`、`box(...)` / `wall(...)`。

---

## 与 AI Agent 配合使用

Misen 内置完整 Agent Skill（[`skills/misen/SKILL.md`](skills/misen/SKILL.md)），形成标准 4 步导演闭环工作流：

1. **发现资产**：调用 `misen assets --json` 获取真实资产与动作 ID，杜绝幻觉。
2. **编排分镜**：生成 `.misen` 脚本（可选通过 `misen spec --gbnf` 开启约束解码）。
3. **极速体检**：执行 `misen check scene.misen --strict --json` 在 5ms 内消除穿模、切头与越轴。
4. **审片与成片**：用 `--sheet review.png`（`~140ms`）视觉确认构图，再批量渲染四通道 MP4 成片。

---

## 性能基线

以下数据实测于普通集显 **Intel UHD Graphics 630**（Vulkan，Windows 11，Release 构建）：

| 指标 | Misen（`wgpu` 4× MSAA + SSAO） | 无头 Blender（参考） |
| :--- | :--- | :--- |
| **Release 单二进制体积** | **8.36 MB**（含双 53 骨 GLB + 12 段动画） | ~953 MB（缩小 ~114×） |
| **GPU 冷启动初始化** | **125–150 ms** | ~1,300+ ms（提速 ~10×） |
| **零渲染 CPU FK 与构图体检** | **1.77 ms**（315 帧）/ **4.15 ms**（720 帧） | 需手写 `bpy` 脚本 |
| **3×3 分镜联系表 PNG（960×540）** | **138–152 ms** | 数秒 |
| **四通道 720p H.264 MP4 导出** | **19.5 s**（10.5s × 4）/ **31.8 s**（24s × 4 @ **22.6 FPS**） | 数十秒至数分钟 |
| **带动画 `.glb` 导出** | **纯 CPU（零 GPU 初始化）** | 需完整启动 Blender |

---

## 仓库架构

```text
misen/
├── crates/
│   ├── misen-assets/   # 内嵌 CC0 男女 53 骨白模 GLB 与资产清单
│   ├── misen-core/     # 场景 IR、相机数学、资产注册表与结构化错误
│   ├── misen-lang/     # Misen-Pipe 词法/语法解析、校验与内置 GBNF
│   ├── misen-rig/      # 53/24 骨 FK、BVH/glTF 重定向、2-Bone IK、脚底锁地与八段锦
│   ├── misen-render/   # 无头 wgpu 4× MSAA MRT 渲染器、FFmpeg MP4 管道与 GLB 导出
│   └── misen/          # CLI 入口（check / render / assets / spec）
├── npm/misen/          # 零依赖 npm 启动器包（misen-3d）
├── examples/           # 5 个开箱即用 .misen 脚本与示例 CMU 动捕 BVH
├── grammar/            # 形式化 GBNF 文法（misen_pipe.gbnf）
├── skills/misen/       # 官方 Agent Skill（SKILL.md + 完整 DSL 规范）
└── docs/               # 架构设计与实现文档
```

---

## 开源协议

- **代码**：双协议开源，可任选 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。
- **内置 3D 资产**：[CC0-1.0](examples/assets/LICENSE-CC0-Quaternius.txt)（衍生自 Quaternius Universal Animation Library）。
