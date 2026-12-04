# Misen — AI-Native 3D 白模影视分镜预演引擎

> **An ~8.4 MB pure-Rust headless 3D previz & clay-render engine built for AI agents — cinematic DSL, embedded 53-bone CC0 male/female BJD mannequins, multi-pass AI video control (`clay`/`depth`/`normal`/`pose`), CLI, and Agent Skill.**

名称源自电影术语 *Mise-en-scène*（场面调度）。借鉴 [Forma](https://github.com/wrong-nebula/forma) 的 AI-Native 架构哲学，面向 **AI 导演分镜预演** 与 **AIGC 视频二创（即梦 / 可灵 / Wan / ComfyUI 多通道控制）**，用单文件纯 Rust + `wgpu` 引擎替代笨重的无头 Blender 流程。

- **开源协议**：代码采用 `MIT OR Apache-2.0` 双协议；内置雕塑白模资产基于 CC0-1.0（Quaternius 衍生）。
- **核心交互战略**：`CLI + SKILL.md` 为一等公民，单二进制零外链资产即可开箱渲染。

---

## 核心特性

- **声明式影视分镜 DSL（`Misen-Pipe` `.misen`）**：支持画幅（`16:9` / `9:16` / `2.39:1` / `4:3` / `1:1`）、12 种电影运镜（`frame` 语义景别自动构图、`orbit`、`crane`、`push`、`ots`、`dolly_zoom`、`whip` 等）、子弹时间 `speed(1.0..0.35..1.0)`、关系站位 `place` / `face` / `look_at`、`box`/`wall` 白模布景，以及编译期直嵌的零幻觉 GBNF 文法（`misen spec --gbnf`）。
- **内置 53 骨 CC0 双人偶 + 表现力手型 + 脚底锁地**：
  - `male`：53 骨 CC0 健美男性白模（内含 12 段原生战斗/移动动画）
  - `female`：53 骨 CC0 独立雕塑纤细女性 BJD 艺术白模（共享 12 段原生动画）
  - `capsule`：24 骨程序化胶囊骨架
  - 内置 24s 完整八段锦 `baduanjin` 与基础武术动作，支持导入外部 `.bvh` / `.glb`（`file://`）
  - `hand_pose = relaxed | dance | fist | sword_finger | open` 五种表现力手型预设
  - 2-Bone 腿部 IK 脚底锁地（Foot Locking）与本地空间 TRS SLERP 跨段丝滑过渡
- **影棚级无头 GPU 多通道 MRT 渲染**：
  - 4× 硬件 MSAA + `Rgba16Float` HDR + 2048px 16-tap 柔光影棚软影 + 12-tap SSAO + 无缝摄影棚弧面背景墙（`cyclorama`）
  - 单 Pass 同步输出 4 路 AIGC 控制视频：`clay.mp4`、`depth.mp4`（ControlNet 自适应深度）、`normal.mp4`、`pose.mp4`（OpenPose 骨架）
  - `~140 ms` 生成 3×3 分镜审片联系表 PNG；`--glb` 纯 CPU 零 GPU 初始化导出带动画与相机的 `.glb`
- **零渲染 CPU 导演体检**：`< 5 ms` 全片检查在画率、切头帧、脚底穿地与 180° 越轴跳切。

---

## 快速开始

```bash
# 1. 构建 Release 单二进制（约 8.4 MB）
cargo build --release

# 2. 查看内置资产与语法速查表
./target/release/misen assets
./target/release/misen spec

# 3. 零渲染导演构图与越轴体检（< 5ms）
./target/release/misen check examples/baduanjin_24s.misen --strict

# 4. 极速渲染 3×3 审片联系表 PNG（~140ms）
./target/release/misen render examples/baduanjin_24s.misen --sheet preview.png --size 960x540

# 5. 一键同步导出四通道 720p H.264 MP4（需本机 PATH 中有 ffmpeg）
./target/release/misen render examples/baduanjin_24s.misen \
  -o output_baduanjin/ --passes clay,depth,normal,pose --size 1280x720 --fps 30

# 6. 纯 CPU 导出烘焙动画 .glb（用于 Blender / Unreal / Three.js）
./target/release/misen render examples/spear_duel.misen --glb output/previz.glb
```

### 示例脚本（[`examples/`](./examples/)）

| 脚本 | 说明 |
| :--- | :--- |
| [`examples/baduanjin_24s.misen`](./examples/baduanjin_24s.misen) | 24 秒完整八段锦单人影棚长片（`female` BJD + `hand_pose=dance` + 6 镜头 Wide/MCU 剪辑） |
| [`examples/continuous_martial_long.misen`](./examples/continuous_martial_long.misen) | 10.5 秒真人 120fps 光学动捕武术影棚片（`male` + CMU BVH + 脚底锁地） |
| [`examples/alley_duel.misen`](./examples/alley_duel.misen) | 窄巷双人持剑对决（`male` vs `female` + `box` 巷道布景 + `look_at` + `mirror=true`） |
| [`examples/real_sword_previz.misen`](./examples/real_sword_previz.misen) | 持剑原生 53 骨战斗预演（`Sword_Idle` / `Sword_Attack` / `Sword_Attack_RM`） |
| [`examples/spear_duel.misen`](./examples/spear_duel.misen) | 双人红缨长枪对峙（双手持枪副手 IK + 希区柯克变焦 + 子弹时间） |

---

## 仓库结构

```text
misen/
├── crates/
│   ├── misen-assets/   # 内置 CC0 男女 53 骨白模 GLB 与资产清单
│   ├── misen-core/     # 场景 IR、相机数学、资产解析与错误类型
│   ├── misen-lang/     # Misen-Pipe 词法/语法解析器、语义校验与内嵌 GBNF
│   ├── misen-rig/      # 53 骨/24 骨 FK、BVH/glTF 重定向、2-Bone IK、脚底锁地与八段锦
│   ├── misen-render/   # wgpu 无头 4×MSAA MRT 影棚渲染器、MP4 管道与 GLB 导出器
│   └── misen/          # CLI 入口（check / render / assets / spec）
├── examples/           # 5 个开箱即用 .misen 分镜脚本与示例 BVH
├── grammar/            # 正式无歧义 GBNF 文法（misen_pipe.gbnf）
├── skills/misen/       # 配套 Agent Skill（SKILL.md + dsl-spec.md）
└── docs/               # 架构设计与 V0.1 实施计划文档
```

## 实测性能基线（Intel UHD Graphics 630 核显 · Vulkan）

| 指标 | `misen` 正式版（4× MSAA + SSAO + 影棚无影墙） | 对比参考（无头 Blender） |
| :--- | :--- | :--- |
| **Release 单二进制体积** | **8.36 MB**（含内置 `male` + `female` 双 53 骨 GLB + 12 动作 + 八段锦） | ~953 MB（缩小 ~114×） |
| **冷启动 GPU 初始化** | **~125–150 ms** | ~1,300+ ms（提速 ~10×） |
| **零渲染 CPU FK + 构图体检** | **1.77 ms**（315 帧） / **4.15 ms**（720 帧） | 无内置（需手写 `bpy`） |
| **3×3 审片联系表 PNG（960×540）** | **~138–152 ms**（含 4× MSAA + 2048px 软影 + SSAO） | 数秒至十几秒 |
| **动画 `.glb` 导出（`--glb`）** | **纯 CPU 零 GPU 初始化** | 需完整启动 Blender |
| **4 路 720p H.264 MP4 同步导出** | **19.5 s**（10.5s 动捕 4 路） / **31.8 s**（24s 八段锦 4 路 @ **22.6 FPS**） | Compositor 通常数十秒至分钟级 |

## 文档索引

- [Misen-Pipe (`.misen`) 完整语法规范](./skills/misen/references/dsl-spec.md)
- [正式 GBNF 约束文法](./grammar/misen_pipe.gbnf)
- [Agent Skill 定义](./skills/misen/SKILL.md)
- [系统架构设计文档](./docs/2026-12-03-misen-architecture-design.md)
- [V0.1 实施计划](./docs/2026-12-03-misen-v0.1-implementation-plan.md)
