# Misen-Pipe (`.misen`) 影视分镜 DSL 语法规范 v1.0

- **所属项目**：`misen`
- **适用版本**：V0.1 – V1.x（`misen-lang` 解析器与 `misen spec` / `misen spec --gbnf` 的唯一权威规范）
- **设计参考**：吸收 **Forma (`Forma-Pipe`)** 的极简无歧义声明式管道与语义关键词约束，结合 **Blender / 影视工业** 成熟的场面调度（Blocking）、景别、运镜、变速与剪辑数据模型。

---

## 1. 设计原则

1. **声明式、无控制流、强确定性**：只有常量定义、管道声明和内联诊断查询三类语句；没有 `if` / `for` / 函数定义 / 大括号 / 缩进敏感。
2. **影视语言优先，消灭底层数学**：默认用景别（`wide` / `medium` / `close_up`）、机位角度（`low` / `high` / `dutch`）、构图法则（`thirds_left`）、关系调度（`face(hero)` / `place(front_of=hero)`）表达，同时保留精确坐标供细调。
3. **语义枚举免引号 + 宽容别名**：高频枚举关键词直接进入语法（配合 GBNF 约束解码 0% 拼写错误），并提供少量符合行业直觉的同义别名（如 `cu` / `close_up`、`dolly` / `push`）。
4. **全语法可压入 ~75 行无歧义 GBNF**：解析器简洁轻量，所有语法/语义错误精确到 `line:col` 并附带可执行修复提示。

---

## 2. 坐标系与物理单位

| 维度 | 约定 | 说明 |
| :--- | :--- | :--- |
| **坐标系** | 右手 **Y-up** | 与 glTF 2.0 / Mixamo / Three.js 原生一致；地面位于 `y = 0` |
| **长度** | **米（m）** | 标准人偶身高约 `1.75m` |
| **角度** | **度（deg）** | `yaw = 0` 默认面朝 `+Z`；右手定则绕 `+Y` 旋转 |
| **时间** | **秒（s）** | 全局时间轴从 `0.0` 起算 |
| **焦段** | **35mm 等效焦距（mm）** | 默认 `50`（范围 `12..250`） |
| **画幅** | **宽高比** | `16:9`（默认）、`9:16`（竖屏短剧）、`2.39:1`（电影宽银幕）、`4:3`、`1:1` |

---

## 3. 词法与基础类型

* **注释**：`#` 到行尾。
* **多行续接**：行首为 `|` 时自动拼接到上一条语句。
* **字面量**：
  * **数值**：`1.8`、`-35`、`50`（支持常量表达式 `+ - * /`）
  * **字符串**：`"spear_spin"`、`"file://mocap/a.bvh"`（用于资产名/路径）
  * **布尔**：`true` / `false`
  * **三维向量**：`(x, y, z)`
  * **区间/曲线范围**：`a..b`（两点平滑插值），以及三段变速范围 `a..b..c`（如 `speed(1.0..0.25..1.0)` 子弹时间变速）
  * **画幅字面量**：`16:9`、`9:16`、`2.39:1`、`4:3`、`1:1`
  * **语义锚点**：`actor.anchor`，内置 6 个标准锚点：`head`、`chest`、`pelvis`、`hand_r`、`hand_l`、`feet`（省略 `.anchor` 时默认取 `chest`）

---

## 4. 四类语句规范

### 4.1 常量绑定（可选）
用于统一管理节拍时间、距离或镜头参数，避免多角色对戏手算错位：
```text
t_intro  = 1.6
t_strike = 2.2
dist_duel = 3.2
```

---

### 4.2 舞台、画幅、灯光与布景：`stage = ...`（全局唯一）

未声明 `stage` 时默认等价于 `stage = cyclorama(grey=0.84, shadow=0.65) | aspect(16:9) | light(preset=studio)`。

| 算子 | 参数 | 说明 |
| :--- | :--- | :--- |
| `cyclorama(...)` | `grey=0.84`, `shadow=0.65` | 无缝灰白无影棚地面 + 渐变背景 |
| `void(...)` | `grey=0.84` | 纯色无地面背景（适合悬浮或纯底色预览） |
| `aspect(...)` | `16:9 \| 9:16 \| 2.39:1 \| 4:3 \| 1:1` | 声明画幅比例；`misen check` 与渲染默认按此画幅计算构图 |
| `light(...)` | `preset=studio \| rembrandt \| rim_noir \| overhead`, `yaw=35`, `pitch=55`, `soft=0.72`, `fill=0.48` | 棚拍布光预设与细调；强烈影响 AI 视频重绘时的明暗光影继承 |
| `prop(...)` | `asset`, `at=(0,0,0)`, `yaw=0`, `scale=1.0`, `on=other_prop` | 摆放静态白模布景/道具（支持内置块体、本地 `.glb` 或 Forma 导出件；`on=` 预留解析） |
| `box(...)` / `wall(...)` | `at=(0,1,0)`, `size=(1,2,1)`, `yaw=0`, `grey=0.70` | 摆放白模建筑块/巷道墙/掩体/台阶（无需外部 `.glb`） |
| `wind(...)` | `dir=(1,0,0.25)`, `speed=2.0`, `gust=0.35` | 舞台风场（驱动 NeDO 布料的阵风飘动与起伏） |

---

### 4.3 角色、关系调度与动作时间轴：`<name> = mannequin(...)`

支持声明多个角色；别名 `actor(...)` 等价于 `mannequin(...)`。允许先定义角色，后用 `<name> | act(...)` 续写时间轴。

#### 外观、道具与空间调度算子
| 算子 | 参数 | 说明 |
| :--- | :--- | :--- |
| `mannequin(...)` / `actor(...)` | `asset`, `at=(0,0,0)`, `yaw=0`, `scale=1.0` | 加载内置（`male` / `female` / `capsule`）或外部 `.glb` 关节白模 |
| `place(...)` | `front_of \| behind \| left_of \| right_of = target`, `dist=2.0`, `on=prop` | 相对空间调度，消灭手算绝对坐标（支持前向引用；`on=` 预留解析） |
| `face(...)` | `target`（角色名或 `(x,y,z)`） | 自动转向面向目标，消灭心算 `yaw` |
| `look_at(...)` | `target`（角色名或 `(x,y,z)`） | 头部视线实时追踪目标（原生 glTF 骨架生效，自然颈部限幅转动） |
| `wear(...)` | `kind`（`"cloak"`/`"cape"`、`"skirt"`/`"dress"`、`"ribbon"`/`"sash"`）, `grey=0.72`（`skirt` 0.82 / `ribbon` 0.65）, `color=crimson \| teal \| "#c83e4d" \| (r,g,b)`, `stiffness=1.0`（`ribbon` 0.8）, `length=1.0` | 穿戴内置 NeDO 神经物理布料预设（自动胶囊体与舞台块体/柱体防穿模、渲染期 Loop 平滑细分与 Charlie Sheen 织物着色；不写 `color` 默认灰白模，不写 `wear` 零开销） |
| `equip(...)` | `asset`, `hand=right \| left`, `grip=one_hand \| two_hand`, `offset=(0,0,0)`, `rot=(0,0,0)` | 手部挂载武器/道具；`hand=right, grip=two_hand` 启用左手 2-Bone IK 自动贴合（53 骨与 `capsule` 均支持） |
| `tint(...)` | `body=0.76`, `joint=0.36`, `prop=keep \| clay` | 控制白模灰度及道具是否保留原色（如木枪杆 + 红缨） |

#### 动作表演时间轴算子
| 算子 | 参数 | 说明 |
| :--- | :--- | :--- |
| `act(...)` | `clip`, `dur=2.0`, `t=auto`, `blend=0.2`, `speed=1.0`, `root=keep_xz \| in_place \| reset`, `loop=false`, `clip_in=0`, `clip_out=`, `mirror=false`, `hand_pose=relaxed \| dance \| fist \| sword_finger \| open` | 播放动捕/内置片段；支持片段裁剪（`clip_in`/`clip_out`）、左右镜像（`mirror`）、手指造型预设（`hand_pose`）与自动 2-Bone 腿部 IK 脚底锁地防滑步；传 `t=` 时对齐绝对时刻 |
| `hold(...)` | `dur=1.0` | 定格当前最后一帧姿势 |
| `wait(...)` | `dur=1.0` | 原地待机推进时间游标（用于多人对戏错峰出手） |
| `move_to(...)` | `at=(x,0,z)`, `dur=1.5`, `facing=auto \| deg`, `ease=smooth \| linear \| in \| out \| in_out` | 显式走位位移（让原地动捕也能完成全场调度） |

---

### 4.4 镜头、运镜、变速与剪辑：`<shot_name> = cam(...)`

#### 相机基座与风格算子
| 算子 | 参数 | 说明 |
| :--- | :--- | :--- |
| `cam(...)` | `lens=50`（支持 `35..85` 变焦）, `dutch=0`（别名 `roll`）, `shake=0.0` | 创建相机；`dutch` 产生荷兰斜角压迫/失衡感，`shake` 快捷设置手持幅度 |
| `handheld(...)` | `amp=0.015`, `freq=1.6` | 真实肩扛/手持低频呼吸漂移（支持别名 `shake`） |
| `speed(...)` | `rate`（如 `0.35` 升格慢放，或 `1.0..0.25..1.0` 速度曲线） | 镜头内时间变速 / 子弹时间 Speed Ramp（仅影响该镜头内世界时间流速，剪辑时长仍由 `cut` 决定） |

#### 影视运镜算子（每个镜头选 1 个主运镜）
| 算子 | 参数 | 说明 |
| :--- | :--- | :--- |
| `frame(...)` | `target`, `shot=ews \| ws \| mls \| ms \| mcu \| cu \| ecu`, `side=front \| front_left \| front_right \| left \| right \| back`, `angle=eye \| low \| high \| birds_eye`, `rule=center \| thirds_left \| thirds_right`, `pitch=<deg>` | **语义景别自动构图**：按角色身高与焦段自动反算机位，保证三分法构图且不切头（可用 `pitch=` 覆写俯仰角） |
| `static(...)` | `at=(x,y,z)`, `look=target` | 精确固定机位 |
| `track(...)` / `follow(...)` | `target`, `offset=(x,y,z)`, `lag=0.0` | 跟拍目标（`lag` 模拟云台阻尼延迟） |
| `orbit(...)` | `target`, `r=3.6`, `yaw=-30..60`, `h=1.3` | 环绕运镜 |
| `push(...)` / `dolly(...)` | `target`, `from=(x,y,z)`, `to=(x,y,z)`, `ease=smooth \| linear \| in \| out \| in_out` | 轨道推拉运镜 |
| `truck(...)` | `target`, `lateral=-2.0..2.0`, `dist=3.2`, `h=1.35` | 横移滑轨运镜 |
| `crane(...)` / `jib(...)` | `target`, `h=0.8..3.2`, `dist=3.8`, `yaw=0` | 摇臂升降大场面运镜 |
| `pan(...)` | `at=(x,y,z)`, `yaw=-25..25`, `pitch=0` | 定点左右摇镜 |
| `tilt(...)` | `at=(x,y,z)`, `pitch=-20..20`, `yaw=0` | 定点上下仰俯摇镜（如从枪尖摇至面部） |
| `ots(...)` | `over=actor_a`, `look=actor_b`, `side=right \| left`, `dist=1.8`, `h=1.55` | 双人过肩镜头（Over-The-Shoulder） |
| `dolly_zoom(...)` | `target`, `shot=ms`, `lens=28..85` | 希区柯克变焦（主体等大、背景透视压缩） |
| `whip(...)` | `from=target_a`, `to=target_b`, `at=(x,y,z)`, `ease=smooth \| linear \| in \| out \| in_out` | 快速甩镜切换焦点 |

> **景别缩写全称对照（别名互通）**：`ews`（`extreme_wide` 大远景）、`ws`（`wide` 全景）、`mls`（`cowboy` 七分身中全景）、`ms`（`medium` 中景）、`mcu`（`medium_cu` 中近景）、`cu`（`close_up` 特写）、`ecu`（`extreme_cu` 大特写）。

#### 剪辑与转场算子（每个镜头必选 1 个）
| 算子 | 参数 | 说明 |
| :--- | :--- | :--- |
| `cut(...)` | `cut(t0, t1)` **或** `cut(dur=1.8)` | 硬切区间；`cut(dur=...)` 自动紧接上一镜头结尾 |
| `dissolve(...)` | `dur=2.0`, `over=0.35` | 声明叠化过渡（当前解析保留 `over`，渲染阶段暂按硬切处理，叠化像素混合待后续版本实现） |
| `fade_in(...)` / `fade_out(...)` | `dur=0.4` | 叠加在片头/片尾的黑场淡入淡出 |

---

### 4.5 内联导演查询语句（可选，对标 Forma `clearance` / `section`）
写在脚本任意顶层位置，`misen check` 会将精确数值直接回显在诊断结果里：
```text
distance(hero, rival, at=1.6)     # 返回 1.6s 时两角色三维/水平间距
framing(shot2, hero)              # 返回 shot2 内 hero 头部在画占比（百分比）
```

---

## 5. 完整范例：竖屏/宽银幕武术长枪分镜预演

```text
t_intro  = 1.6
t_leap   = 2.4
t_finish = 2.0

# 1. 电影宽银幕 + 伦勃朗戏剧光棚拍
stage = cyclorama(grey=0.82, shadow=0.72)
      | aspect(2.39:1)
      | light(preset=rembrandt, yaw=40, pitch=52, soft=0.65)
      | prop("pillar_low", at=(-2.6, 0, -1.8))

# 2. 主角：持红缨长枪
hero  = mannequin("male", at=(0, 0, 0))
      | equip("spear", hand=right, grip=two_hand)
      | tint(body=0.76, prop=keep)
      | act("martial_ready", dur=t_intro)
      | act("spear_spin_jump", dur=t_leap, blend=0.25, root=keep_xz)
      | act("lunge_flourish", dur=t_finish, blend=0.20)

# 3. 对手：关系定位在主角前方 3.2m 并自动面朝主角
rival = mannequin("female")
      | place(front_of=hero, dist=3.2)
      | face(hero)
      | tint(body=0.58)
      | act("guard_idle", dur=t_intro)
      | act("step_back_dodge", t=t_intro, dur=t_leap, blend=0.20)
      | hold(dur=t_finish)

# 4. 四镜头电影分镜（过肩对峙 -> 摇臂子弹时间慢动作 -> 希区柯克变焦压迫 -> 特写收尾）
shot1 = cam(lens=50)
      | ots(over=rival, look=hero, side=right)
      | cut(dur=t_intro) | fade_in(0.3)

shot2 = cam(lens=35)
      | crane(hero.chest, h=0.9..2.8, dist=3.9, yaw=-25..55)
      | speed(1.0..0.35..1.0)
      | cut(dur=t_leap)

shot3 = cam(lens=50, dutch=6)
      | handheld(amp=0.014, freq=1.8)
      | dolly_zoom(hero.head, shot=mcu, lens=32..75)
      | cut(dur=1.1)

shot4 = cam(lens=85)
      | frame(hero, shot=cu, side=front_right, angle=low, rule=thirds_left)
      | cut(dur=0.9) | fade_out(0.4)

distance(hero, rival, at=t_intro)
framing(shot2, hero)
```

---

## 6. 解析与 `misen check` 校验契约

1. **语法与类型错误（Exit 2）**：未定义变量、非法参数名、重复参数、未知锚点、同一镜头混用多个互斥运镜、缺少 `cut`/`dissolve`。语法报错含 `line:col` 与修正提示。
2. **资产缺失（Exit 3）**：内置/本地人偶、道具或动作路径不存在时中止，并对内置库做编辑距离模糊匹配推荐候选名。
3. **时间轴校验**：`cut` 区间重叠报 Exit 2。
4. **影视构图体检（默认 Warning，`--strict` 升级为 Exit 2）**：
   - 在画率 `< 95%` 或存在切头帧；
   - 脚底穿地 `< -0.05m`；
   - 硬切跨越双人连线或主运动轴的 180° 越轴线；
   - 静景道具遮挡目标角色视线（路线图计划项）。

---

## 7. 正式 GBNF 语法文件

配套的零语法错误约束解码文法已同步定义于 [`misen_pipe.gbnf`](../../../grammar/misen_pipe.gbnf)（约 70 行），供 `llama.cpp` / `vLLM` / `XGrammar` 及 `misen spec --gbnf` 直接使用。
