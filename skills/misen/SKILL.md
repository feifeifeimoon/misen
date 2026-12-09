---
name: misen
description: Direct, validate, and render headless 3D clay previz videos and multi-pass AI video control channels (clay, depth, normal, pose) in seconds using the `misen` CLI. Use whenever a task involves 3D storyboard blocking, camera choreography, white-model reference videos for AI video-to-video (Jimeng/Kling/Wan/ComfyUI), or multi-pass depth/normal/pose generation.
---

# Misen — Headless 3D Clay Previz Skill

`misen` is a lightweight pure-Rust headless 3D previz CLI. It compiles declarative `Misen-Pipe` (`.misen`) scripts into fast CPU framing checks (`< 5ms`), 3×3 storyboard preview sheets (`~150ms`), animated `.glb` exports, and simultaneous `clay`/`depth`/`normal`/`pose` MP4 control videos.

> **No local install?** Prefix any command below with `npx -y misen-3d` (e.g. `npx -y misen-3d assets --json`, `npx -y misen-3d render demo.misen -o out/ --passes clay,depth,normal,pose`), or install globally via `npm install -g misen-3d`.

## Standard 4-Step Director Workflow

1. **Discover available assets first** (never guess motion/prop IDs):
   ```bash
   misen assets --json
   misen assets baduanjin --kind motion
   ```
   Built-in mannequins include `male` (sculpted 53-bone CC0 athletic male clay mannequin), `female` (sculpted 53-bone CC0 slender female BJD clay mannequin; shares the 12 native combat/locomotion animations), and `capsule` (24-bone procedural). Built-in routines include `baduanjin` (24s complete Eight Brocades), martial arts, and combat clips, plus any local `.bvh` / `.glb` via `file://`.
2. **Write a declarative `.misen` storyboard script** (see `misen spec` or `references/dsl-spec.md`):
   - Use `stage | box(at=..., size=..., grey=...)` (alias `wall(...)`) for alley walls, cover crates, or architectural blocking, and `stage | wind(dir=(1,0,0.3), speed=2.0, gust=0.4)` to animate wind.
   - Use `actor | wear("cloak"|"skirt"|"ribbon", grey=0.72, color=crimson|teal|"#c83e4d"|(r,g,b), stiffness=1.0, length=1.0)` for penetration-free NeDO neural cloth draped on the character (supports optional RGB fabric shading with Charlie sheen & Loop subdivision; defaults to white clay; zero overhead when unused).
   - Prefer relational staging (`place(front_of=hero, dist=3.2) | face(hero) | look_at(hero)`) over manual coordinates.
   - Use `clip_in` / `clip_out`, `mirror=true`, `hand_pose=relaxed|dance|fist|sword_finger|open`, and `blend=0.25` on `act(...)` to trim, mirror, sculpt expressive fingers, and SLERP-crossfade BVH/built-in motions (grounded retargeted clips automatically enable 2-Bone Leg IK Foot Locking).
   - Prefer semantic shot framing (`frame(hero, shot=ms, side=front_right, rule=thirds_left)`) and auto-chained `cut(dur=...)`.
3. **Run zero-render framing & 180° axis diagnostics**:
   ```bash
   misen check scene.misen --strict --json
   ```
   Fix any reported `head_clipped`, `axis_crossings`, or `min_foot_y` penetration before rendering.
4. **Visually inspect a 3×3 contact sheet (`~150ms`), then render final multi-pass MP4s or animated `.glb`**:
   ```bash
   misen render scene.misen --sheet review.png --size 640x360
   misen render scene.misen -o output/ --passes clay,depth,normal,pose --size 1280x720 --fps 30 --motion-blur 3
   misen render scene.misen --glb output/previz.glb --fps 30
   ```

## CLI Quick Reference

| Command | Purpose |
| :--- | :--- |
| `misen check [file\|-] [--strict] [--json] [--fps 30]` | Syntax check + CPU framing/axis diagnostics (reads `stdin` when omitted) |
| `misen render [file\|-] -o <out.mp4>` | Single-pass studio `clay` H.264 MP4 render (default 720p @ 30fps) |
| `misen render [file\|-] -o <dir> --passes clay,depth,normal,pose [--motion-blur 3]` | Single-pass GPU multi-channel video render (optional shutter motion blur) |
| `misen render [file\|-] --sheet <png>` | Fast 3×3 storyboard preview sheet for visual inspection (no FFmpeg needed) |
| `misen render [file\|-] --glb <out.glb>` | CPU-only animated `.glb` export (mesh + skeleton + camera, no GPU/FFmpeg needed) |
| `misen assets [query] [--kind mannequin\|prop\|motion] [--json]` | List or search built-in mannequins, props, and motions |
| `misen spec [--gbnf]` | Print concise syntax sheet or formal GBNF grammar |
