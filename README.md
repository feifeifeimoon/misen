<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/misen-logo-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/misen-logo-light.svg" />
  <img alt="Misen" src="docs/assets/brand/misen-logo-light.svg" width="300" />
</picture>

<br />

**AI-native headless 3D clay previz & multi-pass AI video control engine in pure Rust.**

*Write 15 lines of declarative cinematography. Render synchronized `clay`, `depth`, `normal`, and `pose` videos in seconds — from an 8.4 MB single binary with zero Blender dependencies.*

[![CI](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml/badge.svg)](https://github.com/feifeifeimoon/misen/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/misen-3d.svg?logo=npm)](https://www.npmjs.com/package/misen-3d)
[![Rust](https://img.shields.io/badge/rust-1.82%2B-orange.svg?logo=rust)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Binary Size](https://img.shields.io/badge/single%20binary-8.36%20MB-brightgreen.svg)](#benchmarks)
[![Rendering](https://img.shields.io/badge/backend-wgpu%20(Vulkan%2FMetal%2FDX12)-purple.svg)](https://wgpu.rs)

**English** · [简体中文](README_CN.md)

<br />

<img src="docs/assets/misen_4pass_demo.gif" alt="Misen 4-pass synchronized render: clay, depth, normal, pose" width="840" />

<sub><b>Single-pass GPU MRT output</b> from <code>examples/baduanjin_24s.misen</code> — Top-left: porcelain studio <code>clay</code> · Top-right: ControlNet <code>depth</code> · Bottom-left: world <code>normal</code> · Bottom-right: OpenPose <code>pose</code></sub>

</div>

---

## What is Misen?

Named after *mise-en-scène* (the art of staging, blocking, and camera choreography), **Misen** replaces heavyweight headless Blender pipelines with a tiny, deterministic Rust + `wgpu` CLI designed specifically for **AI director agents** and **video-to-video / ControlNet workflows** (Kling, Jimeng, Wan, ComfyUI).

Instead of writing fragile 500-line `bpy` scripts and fighting 1 GB containers, both humans and LLMs write concise **`.misen`** scripts:

```misen
# 1. Seamless studio cyclorama + Rembrandt lighting
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)

# 2. Built-in 53-bone CC0 porcelain female BJD mannequin + expressive hands
hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | act("baduanjin", dur=14.2, root=in_place, hand_pose=dance)

# 3. Multi-shot camera choreography (auto-chained cuts, zero axis crossings)
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04) | cut(dur=11.4) | fade_in(0.5)
shot2 = cam(lens=76) | orbit(hero.chest,   r=4.1, yaw=6..24, h=1.34) | cut(dur=2.8)  | fade_out(0.5)
```

Then run a single command to validate, preview, and render all 4 control passes simultaneously:

```bash
# 1. Zero-render CPU director check (< 5ms): framing, headroom, foot grounding, 180° rule
misen check examples/baduanjin_24s.misen --strict

# 2. Instant 3×3 storyboard contact sheet (~140ms) for visual inspection
misen render examples/baduanjin_24s.misen --sheet preview.png --size 960x540

# 3. Single-pass 4-channel 720p H.264 export (clay + depth + normal + pose)
misen render examples/baduanjin_24s.misen -o output/ --passes clay,depth,normal,pose --size 1280x720 --fps 30
```

---

## Why Misen?

- **Zero-dependency 8.36 MB single binary** — embeds two CC0 53-bone sculpted clay mannequins (`male` & `female`), 12 native combat/locomotion clips, and a complete 24s Eight Brocades routine. No Blender, no Python, no external asset packs required to get started.
- **Studio-grade 4× MSAA headless rendering** — `Rgba16Float` HDR, 2048px 16-tap Poisson softbox shadows, 12-tap SSAO, analytic foot contact shadows, and a seamless horizontal cyclorama cove — outputting `clay`, `depth`, `normal`, and `pose` in one GPU pass.
- **Built for AI agents from day one** — ships with an official [`SKILL.md`](skills/misen/SKILL.md), a zero-hallucination formal [GBNF grammar](grammar/misen_pipe.gbnf) (`misen spec --gbnf`), `< 5ms` JSON framing/axis diagnostics (`misen check --json`), and `~140ms` 3×3 visual contact sheets.
- **Clean motion & anatomy out of the box** — 5 expressive `hand_pose` presets (`relaxed`, `dance`, `fist`, `sword_finger`, `open`), precomputed **2-Bone Leg IK Foot Locking** to eliminate floor sliding, local-space TRS SLERP crossfades, and dual-hand weapon IK.
- **Pure-CPU `.glb` export** — bake animated characters and cameras into standard `.glb` (`--glb out.glb`) with zero GPU initialization for Blender, Unreal, or Three.js handoff.

---

## Storyboard Contact Sheet Preview (`~150 ms`)

<div align="center">
<img src="docs/assets/contact_sheet_demo.jpg" alt="Misen 3x3 storyboard contact sheet of narrow alley sword duel" width="840" />

<sub><code>misen render examples/alley_duel.misen --sheet preview.png --size 960x540</code> — Dual-character alley blocking (<code>box</code> walls, <code>male</code> vs <code>female</code>, <code>look_at</code> gaze tracking, native 53-bone sword animations) rendered in <b>151 ms</b> on Intel UHD 630 iGPU.</sub>
</div>

---

## Quickstart

### Zero-Install via npm (Recommended)

No Rust toolchain or Blender required — run directly via `npx` with inline heredoc scripts:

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

*(Downloads and SHA-256 verifies the prebuilt native binary for macOS arm64/x64, Linux x64/arm64, or Windows x64 on first run and caches it locally.)*

### Prebuilt Binaries

Download standalone single-file archives from [**GitHub Releases**](https://github.com/feifeifeimoon/misen/releases).

### Build from Source

- **Rust 1.82+** (`cargo`)
- A Vulkan, Metal, or DX12 GPU (integrated GPUs and software fallback adapters work; `--glb` and `check` need no GPU)
- **FFmpeg** on `PATH` (only needed for `.mp4` encoding; `--sheet` PNGs and `--glb` exports need no FFmpeg)

```bash
git clone https://github.com/feifeifeimoon/misen.git
cd misen
cargo build --release
```

The standalone executable is built at `target/release/misen` (`target\release\misen.exe` on Windows).

### CLI Reference

| Command | Description |
| :--- | :--- |
| `misen check [file\|-] [--strict] [--json] [--fps 30]` | Parse, validate, and run `< 5ms` CPU FK framing, headroom, foot-penetration, and 180° rule diagnostics (reads `stdin` when omitted) |
| `misen render [file\|-] --sheet <out.png> [--size 960x540]` | Render a 3×3 keyframe storyboard contact sheet (`~140ms`) |
| `misen render [file\|-] -o <dir> --passes clay,depth,normal,pose` | Single-pass GPU MRT multi-channel H.264 MP4 export (`--size`, `--fps`, `--motion-blur`) |
| `misen render [file\|-] --glb <out.glb> [--fps 30]` | Zero-GPU baked animated `.glb` export (skinned meshes + camera) |
| `misen assets [query] [--kind mannequin\|prop\|motion] [--json]` | Discover built-in mannequins, props, and motions |
| `misen spec [--gbnf]` | Print concise DSL syntax reference or formal GBNF grammar for constrained decoding |

---

## Examples

All 5 examples in [`examples/`](examples/) run out of the box:

| Script | Highlights |
| :--- | :--- |
| [`examples/baduanjin_24s.misen`](examples/baduanjin_24s.misen) | 24s Eight Brocades studio showcase (`female` BJD, `hand_pose=dance`, 6-shot Wide/MCU edit) |
| [`examples/continuous_martial_long.misen`](examples/continuous_martial_long.misen) | 10.5s real 120fps CMU optical mocap (`male`, 2-Bone Leg IK Foot Locking, speed-ramp kick) |
| [`examples/alley_duel.misen`](examples/alley_duel.misen) | Narrow alley sword duel (`male` vs `female`, procedural `box` walls, `look_at`, `mirror=true`) |
| [`examples/real_sword_previz.misen`](examples/real_sword_previz.misen) | Armed 53-bone combat previz (`Sword_Idle` → `Sword_Attack` → `Sword_Attack_RM`) |
| [`examples/spear_duel.misen`](examples/spear_duel.misen) | Two-handed spear standoff (dual-hand IK grip, OTS, crane speed ramp, Hitchcock `dolly_zoom`) |

---

## DSL & Built-in Asset Highlights

- **Mannequins** (embedded CC0-1.0): `male` (53-bone athletic male), `female` (53-bone sculpted slender BJD female), `capsule` (24-bone procedural), or any local rigged `.glb` via `file://`.
- **Motions**: 12 native 53-bone clips (`Idle_Loop`, `Walk_Loop`, `Jog_Fwd_Loop`, `Sprint_Loop`, `Jump_Start`, `Jump_Loop`, `Jump_Land`, `Roll_RM`, `Sword_Idle`, `Sword_Attack`, `Sword_Attack_RM`, `Crouch_Idle_Loop`), built-in 24s `baduanjin`, martial basics, and any local `.bvh` via `file://`.
- **Hand Poses**: `act(..., hand_pose=relaxed | dance | fist | sword_finger | open)`.
- **Cinematography**: `frame` (semantic `ews`/`ws`/`mls`/`ms`/`mcu`/`cu`/`ecu` + rule-of-thirds), `static`, `track`/`follow`, `orbit`, `push`/`dolly`, `truck`, `crane`/`jib`, `pan`, `tilt`, `ots`, `dolly_zoom`, `whip`, `handheld`, `speed(a..b..c)`, `cut`, `fade_in`, `fade_out`.
- **Relational Staging & Blocking**: `place(front_of=hero, dist=3.0)`, `face(hero)`, `look_at(hero)`, `equip("sword", hand=right, grip=one_hand|two_hand)`, `box(...)` / `wall(...)`.

---

## Using Misen with AI Agents

Misen includes an Agent Skill in [`skills/misen/SKILL.md`](skills/misen/SKILL.md) implementing a closed-loop 4-step director workflow:

1. **Discover** assets via `misen assets --json` (no guessing IDs).
2. **Compose** a `.misen` script (optionally constrained with `misen spec --gbnf`).
3. **Verify** zero-render diagnostics with `misen check scene.misen --strict --json`.
4. **Inspect & Render** via `--sheet review.png` (`~140ms`), then render final 4-pass MP4s.

---

## Benchmarks

Measured on a modest **Intel UHD Graphics 630** integrated GPU (Vulkan, Windows 11, Release build):

| Metric | Misen (`wgpu` 4× MSAA + SSAO) | Headless Blender (reference) |
| :--- | :--- | :--- |
| **Release single binary** | **8.36 MB** (with both 53-bone GLBs + 12 clips) | ~953 MB (~114× smaller) |
| **Cold GPU init** | **125–150 ms** | ~1,300+ ms (~10× faster) |
| **Zero-render CPU FK & framing check** | **1.77 ms** (315f) / **4.15 ms** (720f) | Manual `bpy` scripting |
| **3×3 contact sheet PNG (960×540)** | **138–152 ms** | Several seconds |
| **4-pass 720p H.264 MP4 export** | **19.5 s** (10.5s × 4) / **31.8 s** (24s × 4 @ **22.6 FPS**) | Tens of seconds to minutes |
| **Animated `.glb` export** | **Pure CPU (0 GPU init)** | Full Blender startup |

---

## Workspace Architecture

```text
misen/
├── crates/
│   ├── misen-assets/   # Embedded CC0 male/female 53-bone GLBs & asset manifest
│   ├── misen-core/     # Scene IR, camera math, asset registry & structured errors
│   ├── misen-lang/     # Misen-Pipe lexer, parser, validator & embedded GBNF
│   ├── misen-rig/      # 53/24-bone FK, BVH/glTF retargeting, 2-Bone IK, Foot Locking, Baduanjin
│   ├── misen-render/   # Headless wgpu 4× MSAA MRT renderer, FFmpeg MP4 pipe & GLB exporter
│   └── misen/          # CLI entrypoint (check / render / assets / spec)
├── npm/misen/          # Zero-dependency npm launcher package (misen-3d)
├── examples/           # 5 ready-to-run .misen scripts & sample CMU mocap BVH
├── grammar/            # Formal GBNF grammar (misen_pipe.gbnf)
├── skills/misen/       # Agent Skill (SKILL.md + full DSL specification)
└── docs/               # Architecture design & implementation docs
```

---

## License

- **Code**: Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- **Bundled 3D Assets**: [CC0-1.0](examples/assets/LICENSE-CC0-Quaternius.txt) (derived from Quaternius Universal Animation Library).
