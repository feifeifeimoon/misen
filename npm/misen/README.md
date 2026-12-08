# misen-3d

Zero-install npm launcher for [**Misen**](https://github.com/feifeifeimoon/misen) — an 8.7 MB standalone Rust CLI with built-in NeDO neural cloth simulation that renders synchronized `clay`, `depth`, `normal`, and `pose` videos for AI video workflows and AI agents.

## Quickstart

### 1. Render Your First Studio Clay Video (MP4)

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

Render a 720p studio `clay` MP4 video (requires `ffmpeg` on `PATH`), or export all four synchronized control passes (`clay`, `depth`, `normal`, `pose`) at once:

```bash
# Single clay pass
npx -y misen-3d render demo.misen -o demo.mp4

# All 4 synchronized control passes
npx -y misen-3d render demo.misen -o out/ --passes clay,depth,normal,pose
```

### 2. Zero-Dependency Previews (No FFmpeg Required)

```bash
# 3×3 storyboard contact sheet (~150ms)
npx -y misen-3d render demo.misen --sheet preview.png --size 960x540

# Animated .glb with skeleton & camera (CPU-only, no GPU or FFmpeg needed)
npx -y misen-3d render demo.misen --glb demo.glb
```

### 3. Discover Built-in Assets & GBNF Grammar

```bash
npx -y misen-3d assets --json
npx -y misen-3d spec --gbnf
```

## Piping via stdin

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

## How It Works

On first invocation, `misen-3d` downloads and SHA-256 verifies the prebuilt native binary for your OS/architecture (`darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `windows-x64`) from [GitHub Releases](https://github.com/feifeifeimoon/misen/releases) into your local cache directory, then executes it directly with full `stdin`/`stdout` passthrough. Installing globally (`npm install -g misen-3d`) provides both `misen` and `misen-3d` commands.

Full documentation, examples, and the official Agent Skill (`SKILL.md`): https://github.com/feifeifeimoon/misen
