# misen-3d

Zero-install npm launcher for [**Misen**](https://github.com/feifeifeimoon/misen) — an 8.4 MB standalone Rust CLI that renders synchronized `clay`, `depth`, `normal`, and `pose` videos for AI video workflows and AI agents.

## Zero-Install Quickstart

**macOS / Linux (bash / zsh)**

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

**Windows (PowerShell)**

```powershell
@'
stage = cyclorama(grey=0.84, shadow=0.72)
      | aspect(16:9)
      | light(preset=rembrandt, yaw=30, pitch=56, soft=0.84)

hero  = mannequin("female", at=(0, 0, 0))
      | tint(body=0.93, joint=0.78)
      | act("baduanjin", dur=4.8, root=in_place, hand_pose=dance)

shot1 = cam(lens=58)
      | orbit((0, 1.04, 0), r=6.2, yaw=4..22, h=1.04)
      | cut(dur=4.8)
'@ | npx -y misen-3d render --strict --sheet preview.png --size 960x540
```

### Multi-Pass Control Video Export (`clay` + `depth` + `normal` + `pose`)

```bash
npx -y misen-3d render scene.misen -o output/ --passes clay,depth,normal,pose --size 1280x720 --fps 30
```

### Discover Built-in Assets & GBNF Grammar

```bash
npx -y misen-3d assets --json
npx -y misen-3d spec --gbnf
```

## How It Works

On first invocation, `misen-3d` downloads and SHA-256 verifies the prebuilt native binary for your OS/architecture (`darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `windows-x64`) from [GitHub Releases](https://github.com/feifeifeimoon/misen/releases) into your local cache directory, then executes it directly with full `stdin`/`stdout` passthrough. Installing globally (`npm install -g misen-3d`) provides both `misen` and `misen-3d` commands.

Full documentation, examples, and the official Agent Skill (`SKILL.md`): https://github.com/feifeifeimoon/misen
