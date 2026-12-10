use misen_core::*;
use std::collections::HashSet;

pub fn validate_ir(ir: &mut StageIR) -> Result<(), MisenError> {
    if ir.actors.is_empty() {
        return Err(MisenError::Semantic {
            message: "scene defines no actors".into(),
            hint: Some(
                "add e.g. `hero = mannequin(\"female\") | act(\"baduanjin\", dur=6.0)`".into(),
            ),
        });
    }
    if ir.shots.is_empty() {
        return Err(MisenError::Semantic {
            message: "scene defines no shots".into(),
            hint: Some(
                "add e.g. `shot1 = cam(lens=50) | frame(hero, shot=ms) | cut(dur=2.0)`".into(),
            ),
        });
    }

    let mut actor_names = HashSet::new();
    for a in &ir.actors {
        if !actor_names.insert(a.name.clone()) {
            return Err(MisenError::Semantic {
                message: format!("duplicate actor name '{}'", a.name),
                hint: Some("give each actor a distinct variable name (e.g. hero, rival)".into()),
            });
        }
    }

    let check_target = |t: &TargetRef, ctx: &str| -> Result<(), MisenError> {
        if let TargetRef::ActorAnchor { actor, .. } = t {
            if !actor_names.contains(actor) {
                return Err(MisenError::Semantic {
                    message: format!("{ctx} references unknown actor '{actor}'"),
                    hint: Some("declare the actor before referencing it in camera/face ops".into()),
                });
            }
        }
        Ok(())
    };

    let mut place_target: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    for a in &ir.actors {
        if let Some(ref place) = a.place {
            if let Some((_, ref target_actor)) = place.relation {
                if target_actor == &a.name {
                    return Err(MisenError::Semantic {
                        message: format!("actor '{}' place(...) cannot reference itself", a.name),
                        hint: Some("reference a different actor or set at=(x,y,z) directly".into()),
                    });
                }
                if !actor_names.contains(target_actor) {
                    return Err(MisenError::Semantic {
                        message: format!(
                            "actor '{}' place(...) references unknown actor '{target_actor}'",
                            a.name
                        ),
                        hint: None,
                    });
                }
                place_target.insert(a.name.as_str(), target_actor.as_str());
            }
        }
        if let Some(ref face) = a.face {
            check_target(face, &format!("actor '{}' face(...)", a.name))?;
        }
        if let Some(ref look_at) = a.look_at {
            check_target(look_at, &format!("actor '{}' look_at(...)", a.name))?;
        }
    }
    for &start in place_target.keys() {
        let mut cur = start;
        let mut visited = HashSet::new();
        visited.insert(cur);
        while let Some(&next) = place_target.get(cur) {
            if !visited.insert(next) {
                return Err(MisenError::Semantic {
                    message: format!("cyclic place(...) dependency involving actor '{start}'"),
                    hint: Some(
                        "break the cycle by anchoring at least one actor with at=(x,y,z)".into(),
                    ),
                });
            }
            cur = next;
        }
    }

    let mut shot_names = HashSet::new();
    for s in &ir.shots {
        if !shot_names.insert(s.name.clone()) {
            return Err(MisenError::Semantic {
                message: format!("duplicate shot name '{}'", s.name),
                hint: Some("give each shot a distinct variable name (e.g. shot1, shot2)".into()),
            });
        }
        if !s.t_start.is_finite() || !s.t_end.is_finite() {
            return Err(MisenError::Semantic {
                message: format!("shot '{}' has non-finite timing bounds", s.name),
                hint: Some("ensure cut(...) times are finite numbers".into()),
            });
        }
        if s.t_start < -1e-4 {
            return Err(MisenError::Semantic {
                message: format!(
                    "shot '{}' has negative start time ({:.2})",
                    s.name, s.t_start
                ),
                hint: Some("ensure cut(t0, t1) starts at t0 >= 0.0".into()),
            });
        }
        if s.t_end <= s.t_start {
            return Err(MisenError::Semantic {
                message: format!(
                    "shot '{}' has non-positive duration ({}..{})",
                    s.name, s.t_start, s.t_end
                ),
                hint: Some("ensure cut(t0, t1) has t1 > t0 or cut(dur=...) > 0".into()),
            });
        }
        match &s.movement {
            CameraMove::Frame { target, .. }
            | CameraMove::Track { target, .. }
            | CameraMove::Orbit { target, .. }
            | CameraMove::Push { target, .. }
            | CameraMove::Truck { target, .. }
            | CameraMove::Crane { target, .. }
            | CameraMove::DollyZoom { target, .. } => check_target(target, &s.name)?,
            CameraMove::Static { look, .. } => check_target(look, &s.name)?,
            CameraMove::Whip { from, to, .. } => {
                check_target(from, &s.name)?;
                check_target(to, &s.name)?;
            }
            CameraMove::Ots { over, look, .. } => {
                if over == look {
                    return Err(MisenError::Semantic {
                        message: format!(
                            "shot '{}' ots(over={over}, look={look}) cannot reference the same actor",
                            s.name
                        ),
                        hint: Some("ots(...) requires two distinct actors".into()),
                    });
                }
                if !actor_names.contains(over) || !actor_names.contains(look) {
                    return Err(MisenError::Semantic {
                        message: format!(
                            "shot '{}' ots(over={over}, look={look}) references unknown actor",
                            s.name
                        ),
                        hint: None,
                    });
                }
            }
            CameraMove::Pan { .. } | CameraMove::Tilt { .. } => {}
        }
    }

    ir.shots.sort_by(|a, b| a.t_start.total_cmp(&b.t_start));
    for win in ir.shots.windows(2) {
        if win[1].t_start < win[0].t_end - 1e-4 {
            return Err(MisenError::Semantic {
                message: format!(
                    "shots '{}' ({:.2}..{:.2}) and '{}' ({:.2}..{:.2}) overlap",
                    win[0].name,
                    win[0].t_start,
                    win[0].t_end,
                    win[1].name,
                    win[1].t_start,
                    win[1].t_end
                ),
                hint: Some("use `cut(dur=...)` to auto-chain shots without overlap".into()),
            });
        }
    }

    for q in &ir.queries {
        match q {
            InlineQuery::Distance {
                actor_a, actor_b, ..
            } => {
                if !actor_names.contains(actor_a) || !actor_names.contains(actor_b) {
                    return Err(MisenError::Semantic {
                        message: format!("distance({actor_a}, {actor_b}) references unknown actor"),
                        hint: None,
                    });
                }
            }
            InlineQuery::Framing { shot, actor } => {
                if !shot_names.contains(shot) {
                    return Err(MisenError::Semantic {
                        message: format!(
                            "framing({shot}, {actor}) references unknown shot '{shot}'"
                        ),
                        hint: None,
                    });
                }
                if !actor_names.contains(actor) {
                    return Err(MisenError::Semantic {
                        message: format!(
                            "framing({shot}, {actor}) references unknown actor '{actor}'"
                        ),
                        hint: None,
                    });
                }
            }
        }
    }

    Ok(())
}
