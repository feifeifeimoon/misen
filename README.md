<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/misen-logo-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/misen-logo-light.svg" />
  <img alt="Misen" src="docs/assets/brand/misen-logo-light.svg" width="300" />
</picture>

<br />

**A lightweight 3D staging and previz CLI in pure Rust.**

*Write 15 lines of scene script. Render synchronized `clay`, `depth`, `normal`, and `pose` videos with real-time neural cloth simulation — from an 8.8 MB standalone binary, with no Blender required.*

[![CI](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml/badge.svg)](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/misen-3d.svg?logo=npm)](https://www.npmjs.com/package/misen-3d)
[![Rust](https://img.shields.io/badge/rust-1.82%2B-orange.svg?logo=rust)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Binary Size](https://img.shields.io/badge/single%20binary-8.84%20MB-brightgreen.svg)](#benchmarks)
[![Rendering](https://img.shields.io/badge/backend-wgpu%20(Vulkan%2FMetal%2FDX12)-purple.svg)](https://wgpu.rs)

**English** · [简体中文](README_CN.md)

<br />

<img src="docs/assets/misen_4pass_demo.gif" alt="Misen 4-pass synchronized render with NeDO neural cloth: clay, depth, normal, pose" width="840" />

<sub><b>Four aligned passes with built-in NeDO neural cloth &amp; wind</b> from <code>examples/cloak_martial.misen</code> — Top-left: studio <code>clay</code> · Top-right: ControlNet <code>depth</code> · Bottom-left: double-sided <code>normal</code> · Bottom-right: OpenPose <code>pose</code></sub>

</div>

---

## What is Misen?

Named after *mise-en-scène* (staging and camera blocking in film), **Misen** is a small Rust CLI that replaces heavyweight headless Blender setups for **AI agents** and **AI video / ControlNet workflows** (Kling, Jimeng, Wan, ComfyUI).

Instead of writing fragile 500-line `bpy` scripts and managing 1 GB containers, both humans and LLMs write concise **`.misen`** scripts to stage backdrops, character motion, and multi-shot camera moves:

```misen
# 1. Studio backdrop, lighting, and optional wind field
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)
      | wind(dir=(1.0, 0.0, 0.25), speed=2.0, gust=0.45)

# 2. Built-in clay mannequin (53 bones, CC0) + NeDO cloth garment + hand pose
hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | wear("skirt", grey=0.78)
      | act("baduanjin", dur=14.2, root=in_place, hand_pose=dance)

# 3. Multi-shot camera moves and cuts
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=11.4) | fade_in(0.5)
shot2 = cam(lens=76) | orbit(hero.chest,   r=4.1, yaw=6..24, h=1.34) | cut(dur=2.8)  | fade_out(0.5)
```

From a single script, Misen can render synchronized **`clay` / `depth` / `normal` / `pose` MP4 control videos**, produce a **`~150 ms` 3×3 storyboard contact sheet**, or export an **animated `.glb`** with baked skeleton and camera motion.

---

## Why Misen?

- **8.8 MB standalone binary, ready out of the box** — bundles two CC0 53-bone clay mannequins (`male` and `female`), 12 combat and locomotion clips, a full 24s Eight Brocades routine, and a 222 KB [NeDO](https://zhoujingyu.com/nedo/) neural cloth solver. No Blender, Python, or external ML runtime needed.
- **Built-in NeDO neural cloth & wind (`wear` / `wind`)** — drape penetration-free `cloak`, `skirt`, or `ribbon` garments directly in pure Rust using a 114K-parameter learned optimizer with double-sided normal rendering for crisp AI video guidance (zero overhead when unused).
- **Clean studio rendering, four outputs in one pass** — 4× MSAA, soft studio shadows, SSAO, and a seamless cyclorama backdrop, rendering `clay`, `depth`, `normal`, and `pose` simultaneously in one GPU pass.
- **Built for AI agents** — includes an official [`SKILL.md`](skills/misen/SKILL.md), a formal [GBNF grammar](grammar/misen_pipe.gbnf) (`misen spec --gbnf`) for constrained generation, `< 5ms` JSON framing checks (`misen check --json`), and `~140ms` 3×3 preview grids.
- **Natural motion without cleanup** — 5 hand-pose presets (`relaxed`, `dance`, `fist`, `sword_finger`, `open`), leg IK foot locking to prevent floor sliding, smooth crossfades between clips, and two-handed weapon grip IK.
- **CPU-only animated `.glb` export** — export animated characters, props, and camera motion to standard `.glb` (`--glb out.glb`) without needing a GPU, ready to play directly or import into Blender, Unreal, or Three.js *(note: simulated cloth meshes and dynamic lens zoom are rendered in MP4/sheet passes and are not currently baked into `.glb`)*.

---

## Quickstart

### 1. Setup

No Rust toolchain or Blender needed — run directly with `npx -y misen-3d` (on first run, it downloads, SHA-256 verifies, and caches the prebuilt binary for your platform from [GitHub Releases](https://github.com/feifeifeimoon/misen/releases)).

> For regular use, install globally with `npm install -g misen-3d` (to run `misen` directly), or download standalone binaries from [**GitHub Releases**](https://github.com/feifeifeimoon/misen/releases).

Exporting `.mp4` videos requires **FFmpeg** on `PATH` (one-line install if you don't have it yet):

```bash
# macOS (Homebrew)
brew install ffmpeg

# Windows (built-in winget; open a new terminal after installing)
winget install Gyan.FFmpeg

# Ubuntu / Debian
sudo apt install ffmpeg
```

### 2. Render Your First Studio Clay Video (MP4)

Save a short script as `demo.misen`:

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

Render a 720p studio `clay` MP4 video:

```bash
npx -y misen-3d render demo.misen -o demo.mp4
```

To export all four synchronized control videos (`clay`, `depth`, `normal`, `pose`) in one pass, point `-o` to a directory and pass `--passes`:

```bash
npx -y misen-3d render demo.misen -o out/ --passes clay,depth,normal,pose
```

### 3. No FFmpeg Yet? Zero-Dependency Previews

Without FFmpeg, you can still generate a 3×3 storyboard sheet or a playable animated 3D `.glb` file:

```bash
# Render a 3×3 storyboard contact sheet in ~150ms (no FFmpeg required)
npx -y misen-3d render demo.misen --sheet preview.png --size 960x540

# Export an animated .glb with baked skeleton & camera (CPU-only, no FFmpeg or GPU required)
# Playable directly in Windows 3D Viewer, online glTF viewers, or Blender
npx -y misen-3d render demo.misen --glb demo.glb
```

<div align="center">
<img src="docs/assets/contact_sheet_demo.jpg" alt="Misen 3x3 storyboard preview of a narrow alley sword duel" width="840" />

<sub><b>3×3 Storyboard Contact Sheet</b> (<code>misen render examples/alley_duel.misen --sheet preview.png --size 960x540</code>) — Two-character alley duel (simple <code>box</code> walls, <code>male</code> vs <code>female</code>, <code>look_at</code> gaze tracking, built-in sword clips), rendered in <b>151 ms</b> on an Intel UHD 630 integrated GPU.</sub>
</div>

<details>
<summary><b>Prefer not to create a file? Pipe directly via stdin (macOS / Linux / Windows)</b></summary>

**macOS / Linux (bash / zsh)**

```bash
npx -y misen-3d render -o demo.mp4 <<'EOF'
stage = cyclorama(grey=0.84, shadow=0.72) | aspect(16:9) | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)
hero  = mannequin("female", at=(0, 0, 0)) | tint(body=0.93, joint=0.78) | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=4.8)
EOF
```

**Windows (PowerShell)**

```powershell
@'
stage = cyclorama(grey=0.84, shadow=0.72) | aspect(16:9) | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)
hero  = mannequin("female", at=(0, 0, 0)) | tint(body=0.93, joint=0.78) | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=4.8)
'@ | npx -y misen-3d render -o demo.mp4
```

*(Without FFmpeg, swap `-o demo.mp4` for `--sheet preview.png --size 960x540` or `--glb demo.glb`.)*

</details>

---

## Using Misen with AI Agents

Misen includes an Agent Skill in [`skills/misen/SKILL.md`](skills/misen/SKILL.md) (install directly with `npx skills add feifeifeimoon/misen`) built around a 4-step loop:

1. **Discover** built-in assets with `misen assets --json` so the agent never guesses IDs.
2. **Write** a `.misen` script (optionally using `misen spec --gbnf` for constrained decoding).
3. **Check** framing and camera rules in `< 5ms` with `misen check scene.misen --strict --json`.
4. **Preview & Render** a 3×3 grid with `--sheet review.png` (`~140ms`), then export the final 4-pass MP4s.

---

## Examples

All 6 examples in [`examples/`](examples/) run out of the box (e.g. `misen render examples/cloak_martial.misen -o out/ --passes clay,depth,normal,pose`):

| Script | Highlights |
| :--- | :--- |
| [`examples/cloak_martial.misen`](examples/cloak_martial.misen) | 6s CMU 120fps martial arts mocap + NeDO neural `cloak` & wind (`male`, 4-pass double-sided cloth) |
| [`examples/baduanjin_24s.misen`](examples/baduanjin_24s.misen) | 24s Eight Brocades studio routine (`female`, `hand_pose=dance`, 6-shot edit) |
| [`examples/continuous_martial_long.misen`](examples/continuous_martial_long.misen) | 10.5s CMU 120fps optical mocap martial arts (`male`, leg IK foot locking, speed-ramp kick) |
| [`examples/alley_duel.misen`](examples/alley_duel.misen) | Narrow alley sword duel (`male` vs `female`, `box` walls, `look_at`, `mirror=true`) |
| [`examples/real_sword_previz.misen`](examples/real_sword_previz.misen) | Sword combat previz (`Sword_Idle` → `Sword_Attack` → `Sword_Attack_RM`) |
| [`examples/spear_duel.misen`](examples/spear_duel.misen) | Two-handed spear standoff (two-handed grip IK, over-the-shoulder shot, crane speed ramp, `dolly_zoom`) |

---

## CLI & DSL Reference

### CLI Commands

| Command | What it does |
| :--- | :--- |
| `misen check [file\|-] [--strict] [--json] [--fps 30]` | Check framing, clipped heads, foot contact, and 180° axis crossings on CPU in `< 5ms` (reads `stdin` when omitted) |
| `misen render [file\|-] -o <out.mp4>` | Render a single studio `clay` H.264 MP4 video (default 720p @ 30fps) |
| `misen render [file\|-] -o <dir> --passes clay,depth,normal,pose` | Export synchronized multi-pass H.264 MP4 control videos (`--size`, `--fps`, `--motion-blur`) |
| `misen render [file\|-] --sheet <out.png> [--size 960x540]` | Render a 3×3 storyboard preview grid (`~140ms`, no FFmpeg required) |
| `misen render [file\|-] --glb <out.glb> [--fps 30]` | Export animated characters and camera to `.glb` (CPU-only, no GPU or FFmpeg needed) |
| `misen assets [query] [--kind mannequin\|prop\|motion] [--json]` | List built-in mannequins, props, and motion clips |
| `misen spec [--gbnf]` | Print a concise DSL reference or the formal GBNF grammar for constrained decoding |

### DSL & Built-in Assets

- **Mannequins** (bundled CC0-1.0): `male` (53-bone male), `female` (53-bone slender female), `capsule` (24-bone procedural), or any local rigged `.glb` via `file://`.
- **Motions**: 12 built-in 53-bone clips (`Idle_Loop`, `Walk_Loop`, `Jog_Fwd_Loop`, `Crouch_Idle_Loop`, `Jump_Start`, `Roll_RM`, `Punch_Jab`, `Punch_Cross`, `Hit_Chest`, `Sword_Idle`, `Sword_Attack`, `Sword_Attack_RM`), a 24s `baduanjin` routine, martial basics, and any local `.bvh` via `file://`.
- **Hand Poses**: `act(..., hand_pose=relaxed | dance | fist | sword_finger | open)`.
- **Cloth & Wind (NeDO)**: `wear("cloak" | "skirt" | "ribbon", grey=0.72, color="#c83e4d"|crimson|teal|(r,g,b), stiffness=1.0, length=1.0)` on actors, `wind(dir=(1,0,0.25), speed=2.0, gust=0.35)` on `stage`.
- **Camera & Editing**: `frame` (standard shot sizes `ews`/`ws`/`mls`/`ms`/`mcu`/`cu`/`ecu` + rule of thirds), `static`, `track`/`follow`, `orbit`, `push`/`dolly`, `truck`, `crane`/`jib`, `pan`, `tilt`, `ots`, `dolly_zoom`, `whip`, `handheld`, `speed(a..b..c)`, `cut`, `fade_in`, `fade_out`.
- **Staging & Simple Sets**: `place(front_of=hero, dist=3.0)`, `face(hero)`, `look_at(hero)`, `equip("sword", hand=right, grip=one_hand|two_hand)`, `box(...)` / `wall(...)`.

---

## Benchmarks

Measured on an **Intel UHD Graphics 630** integrated GPU (Vulkan, Windows 11, Release build):

| Metric | Misen (`wgpu`, 4× MSAA + SSAO) | Headless Blender (reference) |
| :--- | :--- | :--- |
| **Standalone binary size** | **8.84 MB** (includes mannequins, 12 clips + NeDO weights) | ~953 MB (~108× smaller) |
| **Cold startup** | **125–150 ms** | ~1,300+ ms (~10× faster) |
| **Framing & motion check (CPU-only)** | **1.77 ms** (315f) / **4.15 ms** (720f) | Manual `bpy` scripting |
| **3×3 preview grid PNG (960×540)** | **138–152 ms** | Several seconds |
| **4-pass 720p H.264 MP4 export** | **19.5 s** (10.5s × 4) / **31.8 s** (24s × 4 @ **22.6 FPS**) | Tens of seconds to minutes |
| **Animated `.glb` export** | **CPU-only (no GPU startup)** | Full Blender startup |

---

## Build from Source

- **Rust 1.82+** (`cargo`)
- A Vulkan, Metal, or DX12 GPU (integrated GPUs and software fallback adapters work; `--glb` and `check` need no GPU)
- **FFmpeg** on `PATH` (only required for `.mp4` export; `--sheet` PNGs and `--glb` need no FFmpeg)

```bash
git clone https://github.com/feifeifeimoon/misen.git
cd misen
cargo build --release
```

The binary is built at `target/release/misen` (`target\release\misen.exe` on Windows).

---

## Repository Structure

```text
misen/
├── crates/
│   ├── misen-assets/   # Bundled CC0 male/female GLB mannequins & asset catalog
│   ├── misen-core/     # Scene data structures, camera math & error types
│   ├── misen-lang/     # .misen lexer, parser, validator & GBNF grammar
│   ├── misen-rig/      # Skeleton FK, BVH/glTF retargeting, IK & foot locking
│   ├── misen-cloth/    # Pure-Rust NeDO 114K neural cloth solver & garment presets
│   ├── misen-render/   # Headless wgpu multi-pass renderer, FFmpeg pipe & GLB export
│   └── misen/          # CLI entrypoint (check / render / assets / spec)
├── npm/misen/          # Zero-dependency npm launcher (misen-3d)
├── examples/           # 6 runnable .misen scripts & sample CMU mocap BVH
├── grammar/            # Formal GBNF grammar (misen_pipe.gbnf)
├── skills/misen/       # Agent Skill (SKILL.md + full DSL reference)
└── docs/               # Design notes & implementation docs
```

---

## License

- **Code**: Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- **Bundled 3D Assets**: [CC0-1.0](examples/assets/LICENSE-CC0-Quaternius.txt) (derived from Quaternius Universal Animation Library).
- **Neural Cloth Solver & Weights**: [Apache-2.0](crates/misen-cloth/assets/NOTICE-NeDO.txt). `crates/misen-cloth` is an independent pure-Rust inference implementation using FP16 weights converted from [Neural Deformable Optimizer (NeDO)](https://zhoujingyu.com/nedo/) ([GitHub](https://github.com/zhojyu/nedo)) by Dalian University of Technology & NVIDIA.
