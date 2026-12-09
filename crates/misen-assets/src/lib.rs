use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Mannequin,
    Prop,
    Motion,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct AssetEntry {
    pub id: &'static str,
    pub kind: AssetKind,
    pub tags: &'static [&'static str],
    pub duration_s: Option<f32>,
    pub license: &'static str,
    pub description: &'static str,
}

#[cfg(feature = "bundled-assets")]
static BUNDLED_MANNEQUIN_GLB: &[u8] = include_bytes!("../data/mannequin_cc0.glb");

#[cfg(feature = "bundled-assets")]
static BUNDLED_MANNEQUIN_FEMALE_GLB: &[u8] = include_bytes!("../data/mannequin_female_cc0.glb");

#[cfg(feature = "bundled-assets")]
pub fn bundled_mannequin_glb() -> Option<&'static [u8]> {
    Some(BUNDLED_MANNEQUIN_GLB)
}

#[cfg(not(feature = "bundled-assets"))]
pub fn bundled_mannequin_glb() -> Option<&'static [u8]> {
    None
}

#[cfg(feature = "bundled-assets")]
pub fn bundled_mannequin_female_glb() -> Option<&'static [u8]> {
    Some(BUNDLED_MANNEQUIN_FEMALE_GLB)
}

#[cfg(not(feature = "bundled-assets"))]
pub fn bundled_mannequin_female_glb() -> Option<&'static [u8]> {
    None
}

#[cfg(feature = "bundled-assets")]
const BUNDLED_ASSETS: &[AssetEntry] = &[
    AssetEntry {
        id: "male",
        kind: AssetKind::Mannequin,
        tags: &[
            "humanoid",
            "male",
            "man",
            "athletic",
            "clay",
            "mannequin",
            "53bone",
        ],
        duration_s: None,
        license: "CC0-1.0",
        description:
            "1.75m sculpted 53-bone CC0 male articulated clay mannequin (Quaternius Rigify)",
    },
    AssetEntry {
        id: "female",
        kind: AssetKind::Mannequin,
        tags: &[
            "humanoid",
            "female",
            "woman",
            "slim",
            "bjd",
            "clay",
            "mannequin",
            "53bone",
        ],
        duration_s: None,
        license: "CC0-1.0",
        description: "1.66m sculpted 53-bone CC0 slender female BJD clay mannequin",
    },
    AssetEntry {
        id: "capsule",
        kind: AssetKind::Mannequin,
        tags: &["humanoid", "procedural", "capsule", "lightweight"],
        duration_s: None,
        license: "CC0-1.0",
        description: "Lightweight procedural 24-bone capsule mannequin",
    },
    AssetEntry {
        id: "spear",
        kind: AssetKind::Prop,
        tags: &["weapon", "martial", "spear", "wushu", "polearm"],
        duration_s: None,
        license: "CC0-1.0",
        description:
            "2.5m traditional martial arts wooden spear with steel blade and crimson tassel",
    },
    AssetEntry {
        id: "sword",
        kind: AssetKind::Prop,
        tags: &["weapon", "martial", "sword", "jian", "blade"],
        duration_s: None,
        license: "CC0-1.0",
        description: "1.05m straight martial arts sword with guard and pommel",
    },
    AssetEntry {
        id: "pillar_low",
        kind: AssetKind::Prop,
        tags: &["stage", "architecture", "pillar", "cover", "block"],
        duration_s: None,
        license: "CC0-1.0",
        description: "0.7m x 1.2m architectural clay plinth/pillar for staging and blocking",
    },
    AssetEntry {
        id: "box_crate",
        kind: AssetKind::Prop,
        tags: &["stage", "prop", "box", "crate", "platform"],
        duration_s: None,
        license: "CC0-1.0",
        description: "0.8m cube blocking crate",
    },
    // Embedded CC0 53-bone Quaternius animations (native glTF)
    AssetEntry {
        id: "Idle_Loop",
        kind: AssetKind::Motion,
        tags: &["idle", "standing", "blocking", "dramatic"],
        duration_s: Some(2.0),
        license: "CC0-1.0",
        description: "Natural standing idle loop (53-bone native)",
    },
    AssetEntry {
        id: "Walk_Loop",
        kind: AssetKind::Motion,
        tags: &["locomotion", "walk", "blocking"],
        duration_s: Some(1.2),
        license: "CC0-1.0",
        description: "Natural walk cycle loop (53-bone native)",
    },
    AssetEntry {
        id: "Jog_Fwd_Loop",
        kind: AssetKind::Motion,
        tags: &["locomotion", "jog", "run", "chase"],
        duration_s: Some(0.8),
        license: "CC0-1.0",
        description: "Forward jog/chase loop (53-bone native)",
    },
    AssetEntry {
        id: "Crouch_Idle_Loop",
        kind: AssetKind::Motion,
        tags: &["stealth", "crouch", "cover", "alley"],
        duration_s: Some(1.6),
        license: "CC0-1.0",
        description: "Low crouch cover idle loop (53-bone native)",
    },
    AssetEntry {
        id: "Sword_Idle",
        kind: AssetKind::Motion,
        tags: &["martial", "weapon", "sword", "guard", "combat"],
        duration_s: Some(1.5),
        license: "CC0-1.0",
        description: "Armed sword combat ready stance (53-bone native)",
    },
    AssetEntry {
        id: "Sword_Attack",
        kind: AssetKind::Motion,
        tags: &["martial", "weapon", "sword", "slash", "attack", "combat"],
        duration_s: Some(1.1),
        license: "CC0-1.0",
        description: "Wide sweeping sword slash attack (53-bone native)",
    },
    AssetEntry {
        id: "Sword_Attack_RM",
        kind: AssetKind::Motion,
        tags: &["martial", "weapon", "sword", "lunge", "attack", "combat"],
        duration_s: Some(1.2),
        license: "CC0-1.0",
        description: "Advancing root-motion sword slash lunge (53-bone native)",
    },
    AssetEntry {
        id: "Punch_Jab",
        kind: AssetKind::Motion,
        tags: &["martial", "boxing", "punch", "jab", "combat"],
        duration_s: Some(0.7),
        license: "CC0-1.0",
        description: "Fast lead-hand boxing jab (53-bone native)",
    },
    AssetEntry {
        id: "Punch_Cross",
        kind: AssetKind::Motion,
        tags: &["martial", "boxing", "punch", "cross", "combat"],
        duration_s: Some(0.8),
        license: "CC0-1.0",
        description: "Heavy rear-hand cross punch (53-bone native)",
    },
    AssetEntry {
        id: "Roll_RM",
        kind: AssetKind::Motion,
        tags: &["martial", "dodge", "evade", "roll", "parkour"],
        duration_s: Some(1.1),
        license: "CC0-1.0",
        description: "Tactical combat forward roll (53-bone native)",
    },
    AssetEntry {
        id: "Hit_Chest",
        kind: AssetKind::Motion,
        tags: &["martial", "combat", "hit", "recoil", "damage"],
        duration_s: Some(0.8),
        license: "CC0-1.0",
        description: "Impact recoil stagger from chest strike (53-bone native)",
    },
    AssetEntry {
        id: "Jump_Start",
        kind: AssetKind::Motion,
        tags: &["locomotion", "jump", "aerial", "action"],
        duration_s: Some(0.7),
        license: "CC0-1.0",
        description: "Explosive upward jump takeoff (53-bone native)",
    },
    // Built-in procedural martial arts clips (retargeted via world-space deltas)
    AssetEntry {
        id: "baduanjin",
        kind: AssetKind::Motion,
        tags: &[
            "qigong",
            "baduanjin",
            "martial",
            "wellness",
            "taiji",
            "routine",
        ],
        duration_s: Some(24.0),
        license: "CC0-1.0",
        description:
            "Complete 24s continuous Eight Brocades (Baduanjin / 八段锦完整八式) Qigong routine",
    },
    AssetEntry {
        id: "martial_ready",
        kind: AssetKind::Motion,
        tags: &["martial", "spear", "stance", "ready", "sweep", "wushu"],
        duration_s: Some(1.8),
        license: "CC0-1.0",
        description: "Low martial stance transitioning into forward sweeping thrust",
    },
    AssetEntry {
        id: "spear_spin_jump",
        kind: AssetKind::Motion,
        tags: &[
            "martial", "spear", "aerial", "jump", "spin", "kick", "wushu",
        ],
        duration_s: Some(2.2),
        license: "CC0-1.0",
        description: "Explosive 360-degree leaping split kick with overhead spear twirl",
    },
    AssetEntry {
        id: "lunge_flourish",
        kind: AssetKind::Motion,
        tags: &["martial", "spear", "lunge", "flourish", "finish", "hero"],
        duration_s: Some(2.0),
        license: "CC0-1.0",
        description: "Deep drop-stance lunge into dramatic diagonal spear flourish hold",
    },
    AssetEntry {
        id: "guard_idle",
        kind: AssetKind::Motion,
        tags: &["martial", "idle", "guard", "combat", "stance"],
        duration_s: Some(1.6),
        license: "CC0-1.0",
        description: "Alert combat guard stance with subtle breathing weight shift",
    },
    AssetEntry {
        id: "step_back_dodge",
        kind: AssetKind::Motion,
        tags: &["martial", "dodge", "evade", "defense", "backstep"],
        duration_s: Some(1.8),
        license: "CC0-1.0",
        description: "Quick defensive recoil and angled backstep dodge",
    },
    AssetEntry {
        id: "walk_forward",
        kind: AssetKind::Motion,
        tags: &["locomotion", "walk", "blocking", "dramatic"],
        duration_s: Some(1.6),
        license: "CC0-1.0",
        description: "Steady cinematic forward walk cycle with root displacement",
    },
];

#[cfg(not(feature = "bundled-assets"))]
const BUNDLED_ASSETS: &[AssetEntry] = &[];

pub fn bundled_manifest() -> &'static [AssetEntry] {
    BUNDLED_ASSETS
}

pub fn find_bundled(kind: AssetKind, id: &str) -> Option<&'static AssetEntry> {
    BUNDLED_ASSETS.iter().find(|e| e.kind == kind && e.id == id)
}

pub fn has_bundled(kind: AssetKind, id: &str) -> bool {
    find_bundled(kind, id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[cfg(feature = "bundled-assets")]
    #[test]
    fn manifest_contains_core_cc0_assets_and_glb_under_budget() {
        let glb = bundled_mannequin_glb().expect("bundled CC0 male mannequin GLB present");
        let fglb = bundled_mannequin_female_glb().expect("bundled CC0 female BJD GLB present");
        assert_eq!(&glb[0..4], b"glTF", "valid male GLB magic header");
        assert_eq!(&fglb[0..4], b"glTF", "valid female GLB magic header");
        assert!(
            glb.len() + fglb.len() < 3 * 1024 * 1024,
            "bundled GLBs exceed 3 MB budget: {} bytes",
            glb.len() + fglb.len()
        );

        let entries = bundled_manifest();
        assert!(entries.len() >= 20);
        let mut seen = HashSet::new();
        for e in entries {
            assert_eq!(e.license, "CC0-1.0", "all bundled assets must be CC0-1.0");
            assert!(
                seen.insert((e.kind, e.id)),
                "duplicate bundled asset: {:?} {}",
                e.kind,
                e.id
            );
        }
        assert!(has_bundled(AssetKind::Mannequin, "male"));
        assert!(has_bundled(AssetKind::Mannequin, "female"));
        assert!(has_bundled(AssetKind::Mannequin, "capsule"));
        assert!(has_bundled(AssetKind::Motion, "Sword_Attack"));
        assert!(has_bundled(AssetKind::Motion, "Punch_Cross"));
    }
}
