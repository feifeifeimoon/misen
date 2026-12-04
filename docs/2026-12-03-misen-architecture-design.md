# Misen 立项、产品形态与系统架构设计规范

- **项目名称**：`misen`（源自电影术语 *Mise-en-scène* 场面调度）
- **文档日期**：2026-12-03
- **当前状态**：立项与架构设计定稿（PoC 性能可行性已验证通过）
- **开源协议**：`MIT OR Apache-2.0`（核心内置白模与动作资产严格限定 `CC0-1.0`）

---

## 1. 项目立项（Project Charter）

### 1.1 背景与核心痛点

当前影视分镜预演（Previz）与 AIGC 视频二创（即梦 / 可灵 / Wan / ComfyUI ControlNet）存在显著断层：

1. **AI 视频生成缺精准机位与空间控制**：纯文生视频难以稳定控制运镜轨迹、焦段景别、人物走位与连续武打/交互动作；靠找实拍参考视频转绘则受限于原片机位，无法自由改拍。
2. **传统 3D 软件对 AI Agent 极度不友好**：无头 Blender 安装体积近 1 GB、冷启动 1.3s+、内存占数百 MB，`bpy` 脚本充斥上下文切换与四元数数学，LLM 编写容错率低；且同步导出 `clay` + `depth` + `normal` + `pose` 四路控制视频需要繁琐的 Compositor 节点配置，速度慢、难并发。
3. **缺少面向 Agent 的毫秒级视觉与数值闭环**：现有 3D 引擎不会在渲染前主动告知 LLM“主角切头了”“切镜越轴了”“脚底穿地了”，导致 Agent 只能盲改脚本、反复等待漫长渲染。

### 1.2 项目定位（一句话 Pitch）

> **Misen 是一个 ~10 MB 纯 Rust 编写的无头 3D 白模影视分镜预演引擎——以 `CLI + Agent Skill` 为一等公民，用声明式影视管道语言（`Misen-Pipe`）驱动骨骼白模与镜头调度，零渲染毫秒级体检构图，单 Pass GPU MRT 秒级同步输出 `clay` / `depth` / `normal` / `pose` 四路 AI 视频控制通道。**

### 1.3 目标用户矩阵

| 用户群体 | 核心场景 | 核心价值 |
| :--- | :--- | :--- |
| **AIGC 视频二创创作者** | 为即梦、可灵、Wan、ComfyUI 生产高质量白模动作参考与多通道控制视频 | 摆脱找实拍素材限制，自由定制焦段/机位/动作，同帧输出 4 路对齐底片 |
| **AI 导演 / 短剧漫剧团队** | 将剧本直接编译为可视化分镜预演（Blocking）并迭代审片 | 150ms 出 3×3 联系表审构图，自动校验越轴/出画，几秒出成片 |
| **Agent 与工作流开发者** | 在无头沙盒/云容器中批量、低成本编排 3D 分镜 | ~10 MB 单文件零重依赖，内存低、可高并发，自带 `SKILL.md` 与 `--json` 协议 |

### 1.4 对比无头 Blender 的五维差异化护城河

基于早期单 Crate 原型（`rust-wgpu-poc`，现已退休移除并由正式 `misen` Workspace 替代）在 **Intel UHD Graphics 630 核显（Vulkan）** 上的实测数据：

1. **体量与启动代差**：PoC 单二进制实测 **4.73 MB**（正式版含核心内置资产目标 `< 12 MB`），冷启动 GPU 初始化 **111 ms**（对比 Blender ~953 MB / 1,300+ ms）。
2. **单 Pass MRT 原生多通道**：一次几何绘制同步写出 `Clay`、`Depth`、`Normal`，叠加 CPU 2D `OpenPose` 投影，在核显上 **5.75 秒**完成 4 路 720p 30fps（6s × 4 = 24s）H.264 MP4 同步导出；引入双缓冲异步回读与独显后可达到数百 FPS。
3. **零渲染毫秒级分镜体检**：纯 CPU 遍历 180 帧骨骼 FK 与相机投影仅需 **0.18 ms**，渲染前即自动报告出画率、切头帧数、脚底穿地深度与 180° 越轴警告。
4. **Agent 极速审片闭环**：冷启动 + 9 关键帧 3×3 分镜联系表（`contact_sheet.png`）全程仅 **148.7 ms**，大幅压缩多模态 Agent 迭代延迟与成本。
5. **影视语义 DSL + 逃生舱**：导演级声明语法屏蔽四元数与骨骼矩阵；同时支持一键烘焙导出含骨骼动画与相机动画的标准 `.glb`，无缝衔接到 Blender / Unreal 做终极精修。

### 1.5 明确的非目标（Explicit Non-Goals）

为防止范围蔓延、保持引擎极简锋利，Misen **明确不做**：
- **不做通用 3D 几何建模 / CSG 布尔内核**：静态布景/硬表面道具由外部 `.glb` 导入（可天然与 Forma 互补联动）。
- **不做写实光追材质节点 / 物理流体毛发 / 复杂布料解算**：渲染专注“高质感棚拍灰白模 + 精准 AI 控制通道”。
- **不维护 Blender/UE 双渲染后端**：仅提供标准动画 `.glb` 导出作为向下游精修的逃生舱。
- **不要求 LLM 手写逐帧骨骼关键帧**：动作来源于内置 CC0 资产、外部 `.bvh`/`.glb` 动捕，以及未来可插拔的 Text-to-Motion / Video-to-Mocap 提供者。

---

## 2. 产品形态与演进矩阵（Product Form）

采用 **“内核先行、渐进闭环”** 策略：V1 聚焦可立即形成传播与生产力的 `CLI + SKILL.md` 形态，同时通过清晰的 Crate 边界零重构预留 `MCP`、`Server` 与 `Studio`。

| 产品形态 | Crate / 产物 | 核心职责与受众 | 阶段 |
| :--- | :--- | :--- | :---: |
| **单二进制 CLI（主力）** | `crates/misen` → `misen` | 执行 `.misen` 脚本、输出体检 JSON、联系表 PNG、四通道 MP4、烘焙动画 `.glb`、检索资产 | **V1 核心** |
| **Agent Skill（主力）** | `skills/misen/SKILL.md` + `references/` | 按需加载给 Claude Code / Cursor / Codex / Antigravity；支持 `npx skills add` 安装 | **V1 核心** |
| **轻量内置资产包** | `crates/misen-assets`（feature 可选） | 打包 1~2 个高精 CC0 灰白关节人偶、基础道具与精选核心动作（总体积 < 3 MB，满足 crates.io 10 MB 限制） | **V1 核心** |
| **可选薄 MCP 外壳** | `crates/misen-mcp` → `misen-mcp` | ~200 行 stdio JSON-RPC 薄包装，专供无终端权限的客户端（如 Claude Desktop / 低代码平台） | **V1 可选** |
| **无状态批渲染服务** | `crates/misen-server` + `Dockerfile` | HTTP/1.1 渲染节点（`/v1/diag`、`/v1/sheet`、`/v1/render`），服务短剧/漫剧与 ComfyUI 云端并发 | **V2 扩展** |
| **实时可视化 Studio** | `crates/misen-studio` | 复用同一 `misen-render` `wgpu` 管线，提供左栏 DSL/AI 对话 + 右栏实时 3D 视口 + 底部时间轴微调 | **V3 扩展** |

### 为什么以 `CLI + SKILL.md` 为一等公民而非强绑 MCP？

1. **零常驻 Token 税**：Skill 按需加载（Progressive Disclosure），未触发分镜任务时不占用上下文；仅在需要时读入 `SKILL.md`，需要查阅详表时再读 `references/`。
2. **文件即状态，天然可回溯**：`.misen` 脚本是人类可读的纯文本文件，配合编辑器/Git 即可任意 diff 与回滚，不需要为 MCP 维护复杂的有状态内存会话。
3. **无终端场景无痛兜底**：`misen-mcp` 作为极薄的独立 crate 直接调用 `misen-core`/`misen-rig`/`misen-render`，零重复业务逻辑。

---

## 3. 交互契约：DSL、CLI、Agent Skill 与可选 MCP

### 3.1 `Misen-Pipe` 声明式影视管道语言（V1 规范摘要）

> 完整词法、影视原语、校验规则与范例见独立权威规范：[`dsl-spec.md`](../misen/skills/misen/references/dsl-spec.md) · 约束解码文法见 [`misen_pipe.gbnf`](../misen/grammar/misen_pipe.gbnf)。

设计原则：**面向镜头语言与调度语义，零四元数、零矩阵、强确定性、行号级精准报错。**

```text
# 1. 舞台与静景（支持无影棚灰底、地面阴影强度、外部或 Forma 生成的静态 .glb 场景）
stage = cyclorama(grey=0.84, shadow=0.65)
      | prop("assets/alley_wall.glb", at=(0.0, 0.0, -4.0), yaw=0)

# 2. 角色、道具挂载与动作时间轴（支持内置动作名、本地 .bvh/.glb、以及后续插件 URI）
hero  = mannequin("athletic_m", at=(0.0, 0.0, 0.0), yaw=0)
      | equip("spear", hand="right", grip="two_hand")
      | act("martial_ready", dur=1.8)
      | act("file://mocap/spear_spin.bvh", dur=2.0, blend=0.25, root="keep_xz")
      | act("lunge_flourish", dur=2.2, blend=0.20, speed=1.0)

# 3. 多镜头调度与剪辑时间轴（焦段 mm、景别/跟拍/环绕/推拉/过肩、剪辑区间）
shot1 = cam(lens=50) | track(hero.chest, offset=(2.6, 1.35, 3.2)) | cut(0.0, 1.8)
shot2 = cam(lens=35) | orbit(hero.chest, r=3.7, yaw=-35..75, h=1.25) | cut(1.8, 3.8)
shot3 = cam(lens=72) | push(hero.head, from=(2.3, 1.45, 2.7), to=(1.2, 1.42, 1.65)) | cut(3.8, 6.0)
```

**V1 镜头原语集合**：
- 相机参数：`cam(lens=35|50|85, tilt=0, roll=0, shake=0.0)`
- 运镜算子：`static(at=...)`、`track(target, offset=...)`、`orbit(target, r=, yaw=a..b, h=)`、`push(target, from=, to=, ease="smooth")`、`ots(over=actor_a, look=actor_b, side="right")`（双人过肩）
- 剪辑算子：`cut(t_start, t_end)`（时间轴连续性由校验器自动检查重叠与空洞）

### 3.2 `misen` CLI 命令契约（兼顾人类直觉与 AI 自动化）

遵循现代 Rust CLI（`cargo` / `typst` / `forma`）的清晰子命令规范，总共仅保留 **4 个见名知意的核心子命令**；同时全命令统一支持 `-`（`stdin`）、`--json`、`--strict` 与可执行报错提示（带 `line:col` 和修复建议），配合 `SKILL.md` 供 AI 高效调用：

```text
misen — headless 3D clay previz & multi-pass video engine

COMMANDS:
  check   Validate script & run zero-render framing/axis diagnostics (< 1ms)
  render  Render contact sheet PNG, clay/depth/normal/pose MP4, or animated GLB
  assets  List, search, or pull built-in & local mannequins, props, and motions
  spec    Print concise Misen-Pipe syntax reference (or --gbnf grammar)
```

*(V3 阶段接入 Studio 后，自然扩展第 5 个子命令 `misen preview <file>`，类似 `typst watch`。)*

```bash
# 1. check：语法校验 + 零渲染分镜体检（< 1 ms，类似 cargo check）
misen check scene.misen
misen check scene.misen --strict --json
misen check - --json < scene.misen

# 2. render：唯一出图/出片主命令（人用直白，AI 可一条命令组合产出）
misen render scene.misen -o clay.mp4
misen render scene.misen --sheet review.png
misen render scene.misen -o out/ --passes clay,depth,normal,pose --size 1280x720 --fps 30
misen render scene.misen --strict --sheet review.png -o out/ --passes clay,depth --glb out/previz.glb

# 3. assets：资产发现与扩展包拉取（类似 typst fonts）
misen assets
misen assets spear --kind motion --json
misen assets pull martial-arts-v1

# 4. spec：人类速查语法 & Agent 约束解码（类似 forma spec）
misen spec
misen spec --gbnf
```

退出码统一约定：`0` 成功、`2` DSL 语法/语义错误或 `--strict` 构图体检失败、`3` 资产缺失、`4` 渲染/FFmpeg 编码失败。

**`misen check --json` 紧凑输出示例（< 120 tokens）**：
```json
{
  "ok": true,
  "duration_s": 6.0,
  "shots": 3,
  "frames": 180,
  "cpu_fk_ms": 0.19,
  "metrics": {
    "in_frame_pct": 100.0,
    "head_clipped_frames": 0,
    "min_foot_y_m": -0.004,
    "axis_crossings": [{"at_s": 1.8, "from": "shot1", "to": "shot2"}]
  },
  "warnings": ["shot1->shot2 crosses 180-deg line at 1.80s"]
}
```

### 3.3 `skills/misen/SKILL.md` 与可选 `misen-mcp`

- **`skills/misen/SKILL.md`**（< 250 行）：规定标准 4 步 Agent 导演闭环：`misen assets` 查动作 → 写 `.misen` → `misen check --strict --json` 零渲染排错 → `misen render --sheet` 视觉审构图 → `misen render -o out/ --passes ...` 出四路成片。
- **`skills/misen/references/`**：拆出 `dsl-spec.md`（完整语法表）与 `cinematography-recipes.md`（武打/对话过肩/追逐运镜配方），按需读取。
- **`misen-mcp`**（可选）：与 CLI 完全同构，仅暴露 3 个薄封装工具：`check`、`render`、`assets`（总 Schema `< 550 tokens`）。

---

## 4. 系统分层架构与核心技术设计

### 4.1 Crate 依赖拓扑（严格单向无环）

```text
  misen (CLI bin)    misen-mcp (可选)    misen-server (V2)    misen-studio (V3)
         \                  |                    |                    /
          +-----------------+---------+----------+-------------------+
                                      ▼
                    ┌───────────────────────────────────┐
                    │  misen-lang  (DSL -> StageIR)     │
                    └─────────────────┬─────────────────┘
                                      ▼
          ┌───────────────────────────┴───────────────────────────┐
          ▼                                                       ▼
┌─────────────────────┐                                 ┌─────────────────────┐
│     misen-rig       │                                 │    misen-render     │
│ • Humanoid 24骨规范 │                                 │ • wgpu 单Pass MRT   │
│ • glTF/BVH Retarget │                                 │ • 双缓冲异步回读    │
│ • RootMotion & IK   │                                 │ • SSAO / MotionBlur │
│ • MotionProvider    │                                 │ • OpenPose / Sheet  │
│ • CPU 分镜体检引擎  │                                 │ • FFmpeg 并发管道   │
└──────────┬──────────┘                                 └──────────┬──────────┘
           │                                                       │
           └──────────────────────────┬────────────────────────────┘
                                      ▼
          ┌───────────────────────────────────────────────────────┐
          │                      misen-core                       │
          │   StageIR · 相机与插值数学 · 资产注册表 · GLB 导出    │
          └───────────────────────────┬───────────────────────────┘
                                      ▼
                          ┌───────────────────────┐
                          │     misen-assets      │  (feature: bundled-assets)
                          └───────────────────────┘
```

### 4.2 各 Crate 职责边界（单一职责，可独立编译测试）

| Crate | 职责 | 关键对外接口 | 关键依赖 |
| :--- | :--- | :--- | :--- |
| `misen-core` | 场景中间表示（`StageIR`）、相机数学、时间轴校验、统一资产解析与缓存目录管理、动画 `.glb` 烘焙导出 | `StageIR`, `CameraState`, `AssetRegistry`, `export_animated_glb()` | `glam`, `serde`, `thiserror`, `dirs` |
| `misen-assets` | 内置 CC0 轻量白模、基础道具与核心动作包（编译期可选嵌入，严格 `< 3 MB`） | `bundled_manifest()`, `load_bundled_bytes(id)` | 无重依赖 |
| `misen-lang` | `Misen-Pipe` 词法/递归下降解析器、语义校验、行/列精准错误定位、GBNF 语法导出 | `parse_stage(src) -> Result<StageIR, ParseError>`, `GBNF_GRAMMAR` | `misen-core`, `thiserror` |
| `misen-rig` | 24 骨标准 Humanoid 骨架、glTF 2.0 蒙皮网格与动画加载、BVH 解析与骨骼名自动 Retargeting、Root Motion 衔接与 SLERP 混合、2-Bone 手部持械 IK、零渲染 CPU 分镜体检、`MotionProvider` 插件接口 | `RiggedModel`, `MotionClip`, `MotionProvider`, `eval_timeline()`, `run_diagnostics()` | `misen-core`, `gltf`, `glam` |
| `misen-render` | `wgpu` 无头 GPU 上下文、阴影 Pass、单 Pass 3-MRT（`Clay`/`Depth`/`Normal`）、双缓冲异步回读、半分辨率 SSAO、可选时间累积 Motion Blur、CPU OpenPose 2D 骨骼渲染、联系表拼图、FFmpeg 多路并行编码管道 | `HeadlessRenderer`, `RenderConfig`, `render_contact_sheet()`, `render_passes_to_mp4()` | `misen-core`, `misen-rig`, `wgpu`, `bytemuck`, `png` |
| `misen` | 主 CLI 入口，串联命令分发、参数解析、人类可读/JSON 双模式输出 | `misen` 可执行文件 | 以上所有核心 crate + `clap` |

### 4.3 四个核心技术模块设计细节

#### A. 统一 24 骨 Humanoid 规范与 Retargeting（`misen-rig`）
- **标准骨架**：`Pelvis -> Spine -> Chest -> Neck -> Head` + 左右 `Shoulder / UpperArm / Forearm / Hand` + 左右 `Thigh / Shin / Foot` + 可扩展道具挂点（`WeaponR` / `WeaponL` / 次级飘带槽）。
- **外部资产兼容**：通过内置骨骼命名别名映射表（覆盖 Mixamo `mixamorig:*`、VRM Humanoid、UE Mannequin、CMU/BVH 标准名）+ Bind-Pose 局部坐标系差分校准，将任意 `.glb` / `.bvh` 动作实时重定向到标准 24 骨，无需手工修骨骼名。
- **动作拼接与防穿模**：
  - **Root Motion 连续衔接**：支持 `root="keep_xz"`（下一动作从上一动作结束的 XZ 位置与朝向平滑接续，避免瞬移）；
  - **交叉淡化（Crossfade）**：`Quat::slerp` + 根位置线性/缓动插值；
  - **手部 2-Bone Analytic IK**：武器按主手（`right`）驱动时，副手（`left`）可启用 `grip="two_hand"`，通过解析双骨 IK 自动贴合枪杆/刀柄第二握点，解决双持武器穿模。

#### B. 可扩展动作提供者接口（`MotionProvider` Trait）
```rust
pub trait MotionProvider: Send + Sync {
    fn scheme(&self) -> &str; // "builtin", "file", "t2m", "mocap"
    fn resolve(&self, uri: &str) -> Result<MotionClip, RigError>;
}
```
- V1 内置 `BuiltinProvider`（`misen-assets`）与 `FileProvider`（本地 `.bvh`/`.glb`）。
- V2 可通过配置文件注册外部命令行插件（如 `t2m://...` 调用本地 Text-to-Motion 模型，或 `mocap://ref.mp4` 调用 GVHMR 提取骨骼并按哈希缓存为 `.bvh`），DSL 语法完全不变。

#### C. 双缓冲异步 MRT + 棚拍白模质感管线（`misen-render`）
- **Pass 1（Shadow Map）**：`1024×1024` `Depth32Float`，带正交投影紧贴主角包围盒，避免大场景阴影锯齿。
- **Pass 2（Single-Pass MRT）**：一次 GPU 蒙皮绘制同步输出 3 个 `Rgba8Unorm` 附件：
  1. `clay`：三点棚拍光 + 5×5 PCF 软阴影 + 距离无缝融合无影棚地平线 + 关节/材质区分（灰白亚光粘土、微暗关节球、可选保留武器/红缨材质色）+ AgX 风格色调映射；
  2. `depth`：自适应/可配范围的逆线性深度图（ControlNet Depth 标准，近白远黑）；
  3. `normal`：相机空间法线图（ControlNet Normal 标准）。
- **Pass 2.5（可选后处理）**：半分辨率屏幕空间 AO（SSAO）叠加到 `clay` 增强体积感；开启 `--motion-blur N` 时以子帧采样（如 `N=4`）做快门时间累积，呈现高速武打动态模糊。
- **双缓冲乒乓回读（Ping-Pong Staging Buffers）**：维护 A/B 两套 Staging Buffer，第 `k` 帧提交 GPU 渲染拷贝至 B 的同时，CPU 无阻塞读取 A 并写入 4 个并行的 FFmpeg `stdin` 管道，将端到端帧率提升 1.5×–2.5×。
- **FFmpeg 健壮性策略**：自动探测本机 `ffmpeg` 并校验 `-encoders` 是否包含 `libx264`（避开 Playwright 等仅含 LGPL 编码器的精简版），若无 `libx264` 自动降级 `mpeg4`/`libvpx` 或输出 PNG 序列并给出明确提示。

#### D. 零渲染分镜体检（`misen-rig::diagnostics`）
逐帧仅跑 CPU FK（180 帧 < 0.3 ms），校验四项影视指标：
1. **在画率与切头检测**：投影 `Head`、`Chest`、`Pelvis`、`Feet` 到相机 NDC 空间，统计出画帧与切头帧区间；
2. **180° 越轴检测（Axis of Action）**：单人按运动主轴、双人按角色连线计算相机所在半平面，硬切跨半平面时精确报出切镜时间点；
3. **穿地与悬空检测**：计算双脚最低 `Y`，识别超出容差（如 `< -0.02m`）的穿地帧；
4. **镜头遮挡预估（V0.2）**：用角色胶囊体与静景 AABB 做射线相交，提前发现布景柱子/墙体挡住主角。

### 4.4 错误处理与测试验证策略

- **错误处理**：库 crate 全程使用 `thiserror` 定义结构化错误（严禁 `unwrap`/`panic`），`misen-lang` 错误携带 `line`/`col`/`snippet` 便于 LLM 一轮精准自修复。
- **四层测试体系**：
  1. **单元测试**：各模块内 `#[cfg(test)]`，覆盖四元数 Retargeting、IK 闭合解、Root Motion 拼接、越轴几何判断；
  2. **DSL 快照测试**：`crates/misen-lang/tests/` 使用 `insta` 锁定 AST 与报错诊断输出，防止语法回归；
  3. **离线视觉 Golden 回归**：`crates/misen-render/tests/` 在 CI 中使用软件 Vulkan（Mesa `lavapipe`）渲染固定种子帧，按像素均方误差（PSNR/MAE）校验 `clay`/`depth`/`normal` 无视觉退化；
  4. **性能与合规门禁**：`criterion` 微基准测试（FK/Retargeting）+ `cargo deny check`（CI 自动拦截 GPL/非白名单依赖与漏洞）。

---

## 5. Rust 开源最佳实践目录规划

项目遵循现代 Rust Virtual Workspace 规范（参考 `uv` / `ruff` / `typst` / `forma`），当前先在 `ideas/misen/` 孵化，设计上可直接整体抽离为独立 GitHub 仓库 `misen`：

```text
misen/                                   # Virtual Workspace 根目录 (MIT OR Apache-2.0)
├── .github/
│   └── workflows/
│       ├── ci.yml                       # fmt / clippy / test / cargo-deny (Win + macOS + Linux)
│       └── release.yml                  # cargo-dist 自动发布跨平台二进制与安装脚本
├── Cargo.toml                           # [workspace] + [workspace.dependencies] + [workspace.lints]
├── Cargo.lock
├── rust-toolchain.toml                  # 锁定 MSRV 与 rustfmt / clippy 组件
├── deny.toml                            # 开源协议白名单（防 GPL 传染）与安全审计
├── README.md                            # 定位、动图效果、vs 无头 Blender 基准、Quickstart
├── AGENTS.md                            # Agent 集成与迭代审片闭环指南
├── llms.txt                             # 机器可读全库索引
├── LICENSE-MIT
├── LICENSE-APACHE
├── CHANGELOG.md
├── CONTRIBUTING.md
├── skills/
│   └── misen/
│       ├── SKILL.md                     # 一等公民 Agent Skill（精简核心闭环 < 250 行）
│       └── references/
│           ├── dsl-spec.md              # Misen-Pipe 完整语法手册
│           └── cinematography-recipes.md # 武打 / 双人过肩 / 追逐运镜配方
├── grammar/
│   └── misen_pipe.gbnf                  # 约束解码语法（由 xtask 自动同步校验）
├── crates/
│   ├── misen/                           # 主 CLI 二进制 (`cargo install misen` -> `misen`)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       └── commands/                # check.rs / render.rs / assets.rs / spec.rs
│   ├── misen-core/                      # StageIR、相机数学、资产注册表、动画 GLB 导出
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   └── tests/
│   ├── misen-rig/                       # 24 骨 Humanoid、glTF/BVH Retarget、混合、2-Bone IK、CPU 体检
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   ├── benches/                     # criterion: FK & Retarget 性能基准
│   │   └── tests/
│   ├── misen-render/                    # wgpu 单 Pass MRT、双缓冲、SSAO、Motion Blur、OpenPose、FFmpeg
│   │   ├── Cargo.toml
│   │   ├── shaders/                     # shadow.wgsl / mrt_clay.wgsl / ssao.wgsl / blur.wgsl
│   │   ├── src/
│   │   └── tests/                       # 离线 Golden 渲染回归测试
│   ├── misen-lang/                      # Misen-Pipe 解析器、语义校验、GBNF 生成
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   └── tests/                       # insta 快照测试
│   ├── misen-assets/                    # 内置轻量 CC0 资产 (< 3 MB, feature = "bundled-assets")
│   │   ├── Cargo.toml
│   │   ├── data/                        # default_mannequin.glb / spear.glb / core_motions/
│   │   └── src/lib.rs
│   ├── misen-mcp/                       # [可选薄壳] ~200 行 stdio MCP（默认不在 default-members）
│   ├── misen-server/                    # [V2 预留] 无状态 HTTP/1.1 批渲染微服务 + Dockerfile
│   └── misen-studio/                    # [V3 预留] 同源 wgpu 实时 3D 视口 + DSL 编辑 + 时间轴
├── xtask/                               # 纯 Rust 工程任务 (gen-grammar / pack-assets / bench-blender)
├── examples/                            # 开箱示例 .misen（武术长枪 / 双人过肩对话 / 巷道追逐）
├── docs/                                # 设计文档、DSL 规范、Benchmark 报告
└── bench/                               # 与无头 Blender 的可复现速度/体积/Token 对比套件
```

### 关键 Workspace 配置约定

- `default-members` 仅包含 V1 核心：`misen`、`misen-core`、`misen-lang`、`misen-rig`、`misen-render`、`misen-assets`，确保日常 `cargo build` / `cargo test` 极速完成。
- 扩展资产分发：`misen-assets` 严格控制在 `< 3 MB` 保证 `crates.io` 顺利发布；完整动作扩展包（`.mpack`）托管于 GitHub Releases，由 `misen assets pull` 下载并缓存至系统缓存目录。

---

## 6. 里程碑与路线图（V0.1 → V3）

| 里程碑 | 目标范围 | 验收标准（Exit Criteria） |
| :--- | :--- | :--- |
| **V0.1（真实资产 MVP）** | 搭建 6 个核心 Crate Workspace；接入真实 glTF 2.0 蒙皮白模加载与 `.bvh` Retargeting；完成双缓冲 MRT + SSAO + 健壮 FFmpeg 探测；上线 `misen check/render/assets/spec` 与初版 `SKILL.md` | 用真实 `.glb` 人偶 + 真实 `.bvh` 武术动作跑通 720p 四通道 MP4；核显帧率 ≥ 80 FPS；`misen render --sheet` 冷启动 < 200 ms；二进制 < 12 MB |
| **V0.2（影视调度与武器交互）** | 多角色同场调度；双人过肩 `ots` 与精准越轴/遮挡体检；Root Motion 连续拼接；2-Bone 双手持械 IK；可选 Motion Blur；动画 `.glb` 导出逃生舱；`misen-mcp` 薄壳 | 双人对打/对话分镜可零穿地、零越轴通过；导出 `.glb` 在 Blender 中打开动作与相机完全一致 |
| **V0.3（开源发布版）** | 补齐 30~50 个 CC0 精选动作资产包 + `misen assets pull`；完成 `cargo-dist` 三端自动发版与 `cargo-deny` CI；输出与无头 Blender 的公开 Benchmark 报告 | 单条命令安装运行；公开 3 组实测对比（体积/耗时/Agent Token）与即梦/可灵二创成片案例 |
| **V2（服务与动作生成生态）** | 落地 `misen-server`（无状态 HTTP 批渲染 + Docker）与外部 `MotionProvider` 插件协议（对接 Text-to-Motion / GVHMR 视频提动捕） | 支持 ComfyUI 节点或短剧平台 API 并发调用；任意自然语言/参考视频可转骨骼入库 |
| **V3（可视化 Studio）** | 落地 `misen-studio`（共享 `misen-render` `wgpu` 视口 + 左侧 DSL/AI 面板 + 时间轴拖拽微调） | 所见即所得预览，改动实时同步回 `.misen` 脚本，仍保持单二进制轻量体验 |
