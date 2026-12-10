<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/misen-logo-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/misen-logo-light.svg" />
  <img alt="Misen" src="docs/assets/brand/misen-logo-light.svg" width="300" />
</picture>

<br />

**纯 Rust 编写的轻量级 3D 分镜与动作预演工具。**

*写十几行脚本，几秒钟生成带物理布料模拟的白模（`clay`）、深度（`depth`）、法线（`normal`）和骨架（`pose`）四路视频 —— 单文件仅 8.8 MB，无需安装 Blender。*

[![CI](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml/badge.svg)](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/misen-3d.svg?logo=npm)](https://www.npmjs.com/package/misen-3d)
[![Rust](https://img.shields.io/badge/rust-1.85%2B-orange.svg?logo=rust)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#开源协议)
[![Binary Size](https://img.shields.io/badge/single%20binary-8.84%20MB-brightgreen.svg)](#性能测试)
[![Rendering](https://img.shields.io/badge/backend-wgpu%20(Vulkan%2FMetal%2FDX12)-purple.svg)](https://wgpu.rs)

[English](README.md) · **简体中文**

<br />

<img src="docs/assets/misen_4pass_demo.gif" alt="Misen 内置 NeDO 神经布料四路同步输出：白模、深度、法线、骨架" width="840" />

<sub><b>内置 NeDO 神经布料与风场的四路同步输出</b>（来自 <code>examples/cloak_martial.misen</code>）— 左上：影棚白模 <code>clay</code> · 右上：深度图 <code>depth</code> · 左下：双面法线图 <code>normal</code> · 右下：骨架姿态 <code>pose</code></sub>

</div>

---

## Misen 是什么？

Misen 的名字来自电影术语 *mise-en-scène*（场面调度）。

在做 AI 视频生成或重绘（如可灵、即梦、Wan、ComfyUI）时，如果想精准控制人物动作和运镜，通常需要用 Blender 搭场景、写脚本来导出参考视频——环境动辄上 GB，对 AI Agent 也很难用。

**Misen** 用一个 8.8 MB 的纯 Rust 命令行工具替代这套重型流程。无论是人还是大模型，只需写十几行 **`.misen`** 脚本，就能排好背景、角色动作与多机位镜头：

```misen
# 1. 设置影棚背景墙、布光与可选风场
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)
      | wind(dir=(1.0, 0.0, 0.25), speed=2.0, gust=0.45)

# 2. 放置内置女性白模人偶（53 根骨骼，可免费商用）、穿戴 NeDO 布料并指定手型
hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | wear("skirt", grey=0.78)
      | act("baduanjin", dur=14.2, root=in_place, hand_pose=dance)

# 3. 编排多机位运镜与剪辑
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=11.4) | fade_in(0.5)
shot2 = cam(lens=76) | orbit(hero.chest,   r=4.1, yaw=6..24, h=1.34) | cut(dur=2.8)  | fade_out(0.5)
```

同一份脚本既可以渲染为 **白模 / 深度 / 法线 / 骨架四路 MP4 视频**，也可以在 ~150 ms 内出 **3×3 九宫格分镜预览图**，或直接导出 **带骨骼动画与运镜的 `.glb` 文件**。

---

## 为什么用 Misen？

- **8.8 MB 单文件，开箱即用** —— 内置男女两套 53 骨骼白模人偶（`male` / `female`，CC0 协议）、12 段常用战斗与移动动作、完整的 24 秒八段锦，以及 222 KB 的 [NeDO](https://zhoujingyu.com/nedo/) 神经布料求解器。无需安装 Blender、Python 或任何深度学习框架。
- **内置 NeDO 神经布料与风场（`wear` / `wind`）** —— 纯 Rust 驱动 11.4 万参数学习型物理优化器，一行语法即可穿戴零穿模的披风（`cloak`）、长裙（`skirt`）或飘带（`ribbon`），自动输出双面法线与软阴影，大幅提升古风/武侠/舞蹈 AI 视频重绘的一致性（未穿戴时零开销）。
- **画面干净，一次出四路参考** —— 内置影棚无缝背景墙、柔光阴影、环境光遮蔽（SSAO）与 4× 抗锯齿，一次渲染即可同步输出 `clay`、`depth`、`normal`、`pose`，可直接用于 ControlNet 和视频重绘。
- **对 AI Agent 友好** —— 自带 [`SKILL.md`](skills/misen/SKILL.md) 使用指南和 [GBNF 语法文件](grammar/misen_pipe.gbnf)（`misen spec --gbnf`），配合毫秒级 JSON 构图检查（`misen check --json`）与九宫格预览图，Agent 可以自己写脚本、查问题、看图改镜头。
- **动作自然，不滑步、不僵硬** —— 内置 5 种手型（放松、兰花指、握拳、剑指、张开），支持脚底防滑步锁定（腿部 IK）、动作间平滑过渡以及双手持握武器。
- **纯 CPU 导出动画 `.glb`** —— 无需显卡即可导出带完整骨骼动画、道具与相机轨迹的标准 `.glb` 文件（`--glb out.glb`），可直接播放预览或导入 Blender、Unreal、Three.js 继续制作*（注：神经布料模拟网格与镜头变焦动画目前在 MP4 / 联系表通道渲染，暂未烘焙进 `.glb`）*。

---

## 快速开始

### 1. 准备运行环境

无需安装 Rust 或 Blender，可直接通过 `npx -y misen-3d` 免安装运行（首次运行会自动从 [GitHub Releases](https://github.com/feifeifeimoon/misen/releases) 下载并校验对应平台的预编译文件并缓存到本地）。

> 如需频繁使用，可执行 `npm install -g misen-3d` 全局安装（之后可直接运行 `misen` 命令），或前往 [**GitHub Releases**](https://github.com/feifeifeimoon/misen/releases) 手动下载单文件可执行程序。

导出 `.mp4` 视频需要本机已安装 **FFmpeg**（如尚未安装，可一行搞定）：

```bash
# macOS (Homebrew)
brew install ffmpeg

# Windows（自带 winget，安装后重开终端生效）
winget install Gyan.FFmpeg

# Ubuntu / Debian
sudo apt install ffmpeg
```

### 2. 生成你的第一段白模视频（MP4）

新建一个 `demo.misen` 文件：

```misen
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)

hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)

shot1 = cam(lens=58)
      | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04)
      | cut(dur=4.8)
```

直接渲染输出一段 720p 影棚白模视频（默认输出 `clay` 单路）：

```bash
npx -y misen-3d render demo.misen -o demo.mp4
```

想一次同步导出 **白模 + 深度 + 法线 + 骨架** 四路控制视频，把输出目标改为目录并加上 `--passes` 即可：

```bash
npx -y misen-3d render demo.misen -o out/ --passes clay,depth,normal,pose
```

### 3. 还没装 FFmpeg？两种零依赖预览方式

即使不安装 FFmpeg，也可以直接生成分镜预览图或可播放的 3D 动画文件：

```bash
# 约 150ms 生成 3×3 九宫格分镜预览图（无需 FFmpeg）
npx -y misen-3d render demo.misen --sheet preview.png --size 960x540

# 导出带骨骼动画与相机的标准 .glb 文件（纯 CPU，无需 FFmpeg 和显卡）
# 可直接用 Windows 3D 查看器、在线 glTF Viewer 或 Blender 打开播放动画
npx -y misen-3d render demo.misen --glb demo.glb
```

<div align="center">
<img src="docs/assets/contact_sheet_demo.jpg" alt="Misen 窄巷双人对决 3x3 分镜预览图" width="840" />

<sub><b>3×3 九宫格分镜预览效果</b>（<code>misen render examples/alley_duel.misen --sheet preview.png --size 960x540</code>）— 窄巷双人对决示例（用 <code>box</code> 搭出的巷道、男女双人偶、<code>look_at</code> 视线追踪与内置持剑动作），在 Intel UHD 630 核显上仅需 <b>151 ms</b>。</sub>
</div>

<details>
<summary><b>不想创建文件？通过标准输入（stdin）一行直接试跑</b></summary>

**macOS / Linux（bash / zsh）**

```bash
npx -y misen-3d render -o demo.mp4 <<'EOF'
stage = cyclorama(grey=0.84, shadow=0.72) | aspect(16:9) | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)
hero  = mannequin("female", at=(0, 0, 0)) | tint(body=0.93, joint=0.78) | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=4.8)
EOF
```

**Windows（PowerShell）**

```powershell
@'
stage = cyclorama(grey=0.84, shadow=0.72) | aspect(16:9) | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)
hero  = mannequin("female", at=(0, 0, 0)) | tint(body=0.93, joint=0.78) | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=4.8)
'@ | npx -y misen-3d render -o demo.mp4
```

*（如未安装 FFmpeg，将 `-o demo.mp4` 替换为 `--sheet preview.png --size 960x540` 或 `--glb demo.glb` 即可。）*

</details>

---

## 配合 AI Agent 使用

Misen 内置了 Agent Skill（[`skills/misen/SKILL.md`](skills/misen/SKILL.md)，可通过 `npx skills add feifeifeimoon/misen` 一键安装），Agent 通常按以下 4 步完成一次分镜制作：

1. **查资产**：运行 `misen assets --json` 查看可用的人偶和动作名称，避免编造不存在的 ID。
2. **写脚本**：编写 `.misen` 分镜脚本（需要严格约束格式时可配合 `misen spec --gbnf`）。
3. **查构图**：运行 `misen check scene.misen --strict --json`，5 ms 内发现出画、切头、脚部穿地或越轴问题。
4. **看图再出片**：先用 `--sheet review.png`（约 140 ms）生成九宫格预览图确认画面，满意后再导出四路 MP4 视频。

---

## 内置示例

[`examples/`](examples/) 目录下全部 6 个示例均可直接运行（例如 `misen render examples/cloak_martial.misen -o out/ --passes clay,depth,normal,pose`）：

| 脚本 | 说明 |
| :--- | :--- |
| [`examples/cloak_martial.misen`](examples/cloak_martial.misen) | 6 秒 CMU 120fps 武术动捕 + NeDO 物理披风与风场（`male` 人偶、`wear("cloak")` 四路输出） |
| [`examples/baduanjin_24s.misen`](examples/baduanjin_24s.misen) | 24 秒影棚八段锦（`female` 人偶、`hand_pose=dance` 兰花指、6 镜头剪辑） |
| [`examples/continuous_martial_long.misen`](examples/continuous_martial_long.misen) | 10.5 秒 CMU 120fps 真人动捕武术（`male` 人偶、脚底防滑步锁定、变速飞踢） |
| [`examples/alley_duel.misen`](examples/alley_duel.misen) | 窄巷双人持剑对峙（`male` vs `female`、`box` 巷道、`look_at` 视线、`mirror=true`） |
| [`examples/real_sword_previz.misen`](examples/real_sword_previz.misen) | 持剑战斗动作预演（`Sword_Idle` → `Sword_Attack` → `Sword_Attack_RM`） |
| [`examples/spear_duel.misen`](examples/spear_duel.misen) | 长枪对决（双手握枪、过肩镜头、摇臂升降变速、滑动变焦 `dolly_zoom`） |

---

## 命令与语法速查

### 常用命令

| 命令 | 作用 |
| :--- | :--- |
| `misen check [file\|-] [--strict] [--json] [--fps 30]` | 不启动渲染，5 ms 内检查构图与镜头问题（出画、切头、脚部穿地、越轴）；省略文件名默认从标准输入读取 |
| `misen render [file\|-] -o <out.mp4>` | 渲染单路白模（`clay`）H.264 MP4 视频（默认 720p @ 30fps） |
| `misen render [file\|-] -o <dir> --passes clay,depth,normal,pose` | 一次导出多路 H.264 MP4 参考视频（支持 `--size`、`--fps`、`--motion-blur`） |
| `misen render [file\|-] --sheet <out.png> [--size 960x540]` | 生成 3×3 九宫格分镜预览图（约 140 ms，无需 FFmpeg） |
| `misen render [file\|-] --glb <out.glb> [--fps 30]` | 导出带骨骼动画和相机的 `.glb` 文件（纯 CPU，无需显卡与 FFmpeg） |
| `misen assets [query] [--kind mannequin\|prop\|motion] [--json]` | 查看内置人偶、道具与动作列表 |
| `misen spec [--gbnf]` | 打印精简语法说明，或输出 GBNF 语法文件供模型约束生成 |

### 语法与内置资产速览

- **人偶**（内置 CC0-1.0）：`male`（53 骨男性白模）、`female`（53 骨纤细女性白模）、`capsule`（24 骨胶囊人偶），也支持通过 `file://` 加载本地带骨骼 `.glb`。
- **动作**：内置 12 段常用动作（`Idle_Loop`、`Walk_Loop`、`Jog_Fwd_Loop`、`Crouch_Idle_Loop`、`Jump_Start`、`Roll_RM`、`Punch_Jab`、`Punch_Cross`、`Hit_Chest`、`Sword_Idle`、`Sword_Attack`、`Sword_Attack_RM`）、24 秒 `baduanjin` 与武术基础动作，也支持通过 `file://` 导入本地 `.bvh`。
- **手型预设**：`act(..., hand_pose=relaxed | dance | fist | sword_finger | open)`。
- **布料与风场（NeDO）**：角色支持 `wear("cloak" | "skirt" | "ribbon", grey=0.72, color="#c83e4d"|crimson|teal|(r,g,b), stiffness=1.0, length=1.0)`，舞台支持 `wind(dir=(1,0,0.25), speed=2.0, gust=0.35)`。
- **镜头与剪辑**：`frame`（常用景别 `ews`/`ws`/`mls`/`ms`/`mcu`/`cu`/`ecu` + 三分法构图）、`static`、`track`/`follow`、`orbit`、`push`/`dolly`、`truck`、`crane`/`jib`、`pan`、`tilt`、`ots`、`dolly_zoom`、`whip`、`handheld`、`speed(a..b..c)`、`cut`、`fade_in`、`fade_out`。
- **站位、朝向与简易搭景**：`place(front_of=hero, dist=3.0)`、`face(hero)`、`look_at(hero)`、`equip("sword", hand=right, grip=one_hand|two_hand)`、`box(...)` / `wall(...)`。

---

## 性能测试

以下数据实测于普通核显 **Intel UHD Graphics 630**（Vulkan，Windows 11，Release 构建）：

| 测试项 | Misen（`wgpu`，4× 抗锯齿 + SSAO） | 无头 Blender（参考） |
| :--- | :--- | :--- |
| **单文件体积** | **8.84 MB**（含双人偶、12 段动作与 NeDO 权重） | ~953 MB（缩小约 108 倍） |
| **首次启动耗时** | **125–150 ms** | ~1,300+ ms（提速约 10 倍） |
| **构图与动作检查（纯 CPU）** | **1.77 ms**（315 帧）/ **4.15 ms**（720 帧） | 需手写 `bpy` 脚本 |
| **3×3 九宫格预览图（960×540）** | **138–152 ms** | 数秒 |
| **四路 720p H.264 MP4 导出** | **19.5 s**（10.5s × 4）/ **31.8 s**（24s × 4，**22.6 FPS**） | 数十秒至数分钟 |
| **导出动画 `.glb`** | **纯 CPU（无需启动显卡）** | 需完整启动 Blender |

---

## 从源码编译

- **Rust 1.85+**（`cargo`）
- 支持 Vulkan / Metal / DX12 的显卡（核显或软件回退均可运行；`--glb` 与 `check` 无需显卡）
- **FFmpeg**（仅导出 `.mp4` 视频时需要；导出 `--sheet` 预览图与 `--glb` 无需 FFmpeg）

```bash
git clone https://github.com/feifeifeimoon/misen.git
cd misen
cargo build --release
```

编译后的可执行文件位于 `target/release/misen`（Windows 下为 `target\release\misen.exe`）。

---

## 目录结构

```text
misen/
├── crates/
│   ├── misen-assets/   # 内置 CC0 男女白模 GLB 与资产目录
│   ├── misen-core/     # 场景数据结构、相机计算与错误定义
│   ├── misen-lang/     # .misen 词法/语法解析、校验与 GBNF 语法
│   ├── misen-rig/      # 骨骼驱动、BVH/glTF 动作重定向、IK 与脚底防滑步
│   ├── misen-cloth/    # 纯 Rust NeDO 114K 神经布料求解器与程序化服饰预设
│   ├── misen-render/   # 无头 wgpu 多通道渲染器、FFmpeg 视频导出与 GLB 导出
│   └── misen/          # 命令行入口（check / render / assets / spec）
├── npm/misen/          # 零依赖 npm 启动包（misen-3d）
├── examples/           # 6 个可直接运行的 .misen 示例与 CMU 动捕 BVH
├── grammar/            # GBNF 语法文件（misen_pipe.gbnf）
├── skills/misen/       # 官方 Agent Skill（SKILL.md 与完整语法文档）
└── docs/               # 设计与实现文档
```

---

## 开源协议

- **代码**：采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双协议开源，可任选其一。
- **内置 3D 资产**：[CC0-1.0](examples/assets/LICENSE-CC0-Quaternius.txt)（衍生自 Quaternius Universal Animation Library）。
- **神经布料求解器与权重**：[Apache-2.0](crates/misen-cloth/assets/NOTICE-NeDO.txt)。`crates/misen-cloth` 是独立的纯 Rust 推理实现，内置权重由大连理工大学与 NVIDIA 开源的 [Neural Deformable Optimizer (NeDO)](https://zhoujingyu.com/nedo/)（[GitHub](https://github.com/zhojyu/nedo)）转换而来。
