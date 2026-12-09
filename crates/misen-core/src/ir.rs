use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum AspectRatio {
    Widescreen16x9,
    Vertical9x16,
    Scope239,
    Classic4x3,
    Square1x1,
}

impl AspectRatio {
    pub fn ratio(self) -> f32 {
        match self {
            Self::Widescreen16x9 => 16.0 / 9.0,
            Self::Vertical9x16 => 9.0 / 16.0,
            Self::Scope239 => 2.39,
            Self::Classic4x3 => 4.0 / 3.0,
            Self::Square1x1 => 1.0,
        }
    }

    pub fn default_resolution(self) -> (u32, u32) {
        match self {
            Self::Widescreen16x9 => (1280, 720),
            Self::Vertical9x16 => (720, 1280),
            Self::Scope239 => (1280, 536),
            Self::Classic4x3 => (960, 720),
            Self::Square1x1 => (720, 720),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Widescreen16x9 => "16:9",
            Self::Vertical9x16 => "9:16",
            Self::Scope239 => "2.39:1",
            Self::Classic4x3 => "4:3",
            Self::Square1x1 => "1:1",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightPreset {
    Studio,
    Rembrandt,
    RimNoir,
    Overhead,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct LightSpec {
    pub preset: LightPreset,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub soft: f32,
    pub fill: f32,
}

impl Default for LightSpec {
    fn default() -> Self {
        Self::from_preset(LightPreset::Studio)
    }
}

impl LightSpec {
    pub fn from_preset(preset: LightPreset) -> Self {
        match preset {
            LightPreset::Studio => Self {
                preset,
                yaw_deg: 35.0,
                pitch_deg: 55.0,
                soft: 0.72,
                fill: 0.48,
            },
            LightPreset::Rembrandt => Self {
                preset,
                yaw_deg: 48.0,
                pitch_deg: 46.0,
                soft: 0.45,
                fill: 0.22,
            },
            LightPreset::RimNoir => Self {
                preset,
                yaw_deg: 145.0,
                pitch_deg: 38.0,
                soft: 0.30,
                fill: 0.14,
            },
            LightPreset::Overhead => Self {
                preset,
                yaw_deg: 10.0,
                pitch_deg: 82.0,
                soft: 0.55,
                fill: 0.28,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageKind {
    Cyclorama,
    Void,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropSpec {
    pub asset: String,
    pub at: Vec3,
    pub yaw_deg: f32,
    pub scale: f32,
    pub on: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageBoxSpec {
    pub at: Vec3,
    pub size: Vec3,
    pub yaw_deg: f32,
    pub grey: Option<f32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WindSpec {
    pub dir: Vec3,
    pub speed: f32,
    pub gust: f32,
}

impl Default for WindSpec {
    fn default() -> Self {
        Self {
            dir: Vec3::new(1.0, 0.0, 0.25),
            speed: 0.0,
            gust: 0.35,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageSpec {
    pub kind: StageKind,
    pub grey: f32,
    pub shadow: f32,
    pub aspect: AspectRatio,
    pub light: LightSpec,
    #[serde(default)]
    pub wind: WindSpec,
    pub props: Vec<PropSpec>,
    pub boxes: Vec<StageBoxSpec>,
}

impl Default for StageSpec {
    fn default() -> Self {
        Self {
            kind: StageKind::Cyclorama,
            grey: 0.84,
            shadow: 0.65,
            aspect: AspectRatio::Widescreen16x9,
            light: LightSpec::default(),
            wind: WindSpec::default(),
            props: Vec::new(),
            boxes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    Head,
    Chest,
    Pelvis,
    HandR,
    HandL,
    Feet,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TargetRef {
    ActorAnchor { actor: String, anchor: Anchor },
    Point(Vec3),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationSide {
    FrontOf,
    Behind,
    LeftOf,
    RightOf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaceSpec {
    pub relation: Option<(RelationSide, String)>,
    pub dist: f32,
    pub on_prop: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandSide {
    Right,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GripKind {
    OneHand,
    TwoHand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipSpec {
    pub asset: String,
    pub hand: HandSide,
    pub grip: GripKind,
    pub offset: Vec3,
    pub rot_deg: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropTintMode {
    Keep,
    Clay,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TintSpec {
    pub body: f32,
    pub joint: f32,
    pub prop_mode: PropTintMode,
}

impl Default for TintSpec {
    fn default() -> Self {
        Self {
            body: 0.76,
            joint: 0.36,
            prop_mode: PropTintMode::Keep,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootMode {
    KeepXz,
    InPlace,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EaseKind {
    Smooth,
    Linear,
    In,
    Out,
    InOut,
}

impl EaseKind {
    pub fn apply(self, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Self::Linear => u,
            Self::Smooth | Self::InOut => u * u * (3.0 - 2.0 * u),
            Self::In => u * u,
            Self::Out => 1.0 - (1.0 - u) * (1.0 - u),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandPose {
    #[default]
    Relaxed,
    Dance,
    Fist,
    SwordFinger,
    Open,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ActorOp {
    Act {
        clip: String,
        dur: f32,
        t_start: Option<f32>,
        blend: f32,
        speed: f32,
        root: RootMode,
        looped: bool,
        clip_in: f32,
        clip_out: Option<f32>,
        mirror: bool,
        hand_pose: HandPose,
    },
    Hold {
        dur: f32,
    },
    Wait {
        dur: f32,
    },
    MoveTo {
        at: Vec3,
        dur: f32,
        facing_deg: Option<f32>,
        ease: EaseKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GarmentKind {
    Cloak,
    Skirt,
    Ribbon,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GarmentSpec {
    pub kind: GarmentKind,
    pub grey: f32,
    #[serde(default)]
    pub color: Option<[f32; 3]>,
    pub stiffness: f32,
    pub length: f32,
}

impl GarmentSpec {
    pub fn with_defaults(kind: GarmentKind) -> Self {
        match kind {
            GarmentKind::Cloak => Self {
                kind,
                grey: 0.72,
                color: None,
                stiffness: 1.0,
                length: 1.0,
            },
            GarmentKind::Skirt => Self {
                kind,
                grey: 0.82,
                color: None,
                stiffness: 1.0,
                length: 1.0,
            },
            GarmentKind::Ribbon => Self {
                kind,
                grey: 0.65,
                color: None,
                stiffness: 0.8,
                length: 1.0,
            },
        }
    }

    pub fn resolved_color(&self) -> [f32; 3] {
        self.color.unwrap_or([self.grey, self.grey, self.grey])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorSpec {
    pub name: String,
    pub asset: String,
    pub at: Vec3,
    pub yaw_deg: f32,
    pub scale: f32,
    pub place: Option<PlaceSpec>,
    pub face: Option<TargetRef>,
    pub look_at: Option<TargetRef>,
    pub equips: Vec<EquipSpec>,
    #[serde(default)]
    pub garments: Vec<GarmentSpec>,
    pub tint: TintSpec,
    pub timeline: Vec<ActorOp>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RangeVal {
    pub start: f32,
    pub end: f32,
}

impl RangeVal {
    pub fn constant(v: f32) -> Self {
        Self { start: v, end: v }
    }

    pub fn sample(self, u: f32) -> f32 {
        self.start + (self.end - self.start) * u.clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum SpeedRamp {
    Constant(f32),
    Two(f32, f32),
    Three(f32, f32, f32),
}

impl Default for SpeedRamp {
    fn default() -> Self {
        Self::Constant(1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotSize {
    Ews,
    Ws,
    Mls,
    Ms,
    Mcu,
    Cu,
    Ecu,
}

impl ShotSize {
    /// Approximate vertical framing height in meters for a character of height `actor_h`.
    pub fn frame_height(self, actor_h: f32) -> f32 {
        match self {
            Self::Ews => actor_h * 2.8,
            Self::Ws => actor_h * 1.45,
            Self::Mls => actor_h * 0.95,
            Self::Ms => actor_h * 0.68,
            Self::Mcu => actor_h * 0.44,
            Self::Cu => actor_h * 0.28,
            Self::Ecu => actor_h * 0.16,
        }
    }

    pub fn default_anchor(self) -> Anchor {
        match self {
            Self::Ews | Self::Ws => Anchor::Pelvis,
            Self::Mls | Self::Ms => Anchor::Chest,
            Self::Mcu | Self::Cu | Self::Ecu => Anchor::Head,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameSide {
    Front,
    FrontLeft,
    FrontRight,
    Left,
    Right,
    Back,
}

impl FrameSide {
    pub fn yaw_deg(self) -> f32 {
        match self {
            Self::Front => 0.0,
            Self::FrontRight => 34.0,
            Self::FrontLeft => -34.0,
            Self::Right => 85.0,
            Self::Left => -85.0,
            Self::Back => 180.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraAngle {
    Eye,
    Low,
    High,
    BirdsEye,
}

impl CameraAngle {
    pub fn pitch_deg(self) -> f32 {
        match self {
            Self::Eye => 2.0,
            Self::Low => -18.0,
            Self::High => 26.0,
            Self::BirdsEye => 72.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComposeRule {
    Center,
    ThirdsLeft,
    ThirdsRight,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HandheldSpec {
    pub amp: f32,
    pub freq: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CameraMove {
    Frame {
        target: TargetRef,
        shot: ShotSize,
        side: FrameSide,
        angle: CameraAngle,
        rule: ComposeRule,
        pitch_override: Option<f32>,
    },
    Static {
        at: Vec3,
        look: TargetRef,
    },
    Track {
        target: TargetRef,
        offset: Vec3,
        lag: f32,
    },
    Orbit {
        target: TargetRef,
        radius: f32,
        yaw: RangeVal,
        height: f32,
    },
    Push {
        target: TargetRef,
        from: Vec3,
        to: Vec3,
        ease: EaseKind,
    },
    Truck {
        target: TargetRef,
        lateral: RangeVal,
        dist: f32,
        height: f32,
    },
    Crane {
        target: TargetRef,
        height: RangeVal,
        dist: f32,
        yaw: RangeVal,
    },
    Pan {
        at: Vec3,
        yaw: RangeVal,
        pitch: f32,
    },
    Tilt {
        at: Vec3,
        pitch: RangeVal,
        yaw: f32,
    },
    Ots {
        over: String,
        look: String,
        side: HandSide,
        dist: f32,
        height: f32,
    },
    DollyZoom {
        target: TargetRef,
        shot: ShotSize,
        lens: RangeVal,
    },
    Whip {
        from: TargetRef,
        to: TargetRef,
        at: Vec3,
        ease: EaseKind,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TransitionSpec {
    pub dissolve_over: f32,
    pub fade_in: f32,
    pub fade_out: f32,
}

impl Default for TransitionSpec {
    fn default() -> Self {
        Self {
            dissolve_over: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShotSpec {
    pub name: String,
    pub lens_mm: RangeVal,
    pub dutch_deg: f32,
    pub handheld: Option<HandheldSpec>,
    pub speed: SpeedRamp,
    pub movement: CameraMove,
    pub t_start: f32,
    pub t_end: f32,
    pub transition: TransitionSpec,
}

impl ShotSpec {
    pub fn duration(&self) -> f32 {
        (self.t_end - self.t_start).max(0.001)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InlineQuery {
    Distance {
        actor_a: String,
        actor_b: String,
        at_s: f32,
    },
    Framing {
        shot: String,
        actor: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageIR {
    pub stage: StageSpec,
    pub actors: Vec<ActorSpec>,
    pub shots: Vec<ShotSpec>,
    pub queries: Vec<InlineQuery>,
}

impl StageIR {
    pub fn total_duration(&self) -> f32 {
        let shot_end = self.shots.iter().map(|s| s.t_end).fold(0.0_f32, f32::max);
        if shot_end > 0.0 {
            shot_end
        } else {
            let act_end = self
                .actors
                .iter()
                .map(|a| {
                    let mut cur = 0.0_f32;
                    for op in &a.timeline {
                        match *op {
                            ActorOp::Act { dur, t_start, .. } => {
                                let s = t_start.unwrap_or(cur);
                                cur = cur.max(s + dur);
                            }
                            ActorOp::Hold { dur }
                            | ActorOp::Wait { dur }
                            | ActorOp::MoveTo { dur, .. } => cur += dur,
                        }
                    }
                    cur
                })
                .fold(0.0_f32, f32::max);
            act_end.max(1.0)
        }
    }
}
