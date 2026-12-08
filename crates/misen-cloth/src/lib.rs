pub mod collider;
pub mod energy;
pub mod nn;
pub mod presets;
pub mod solver;

pub use solver::{ClothInstance, SceneClothSimulator, SolverSettings, CLOTH_MAT_ID};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use misen_core::{GarmentKind, GarmentSpec, WindSpec};
    use misen_rig::skeleton::{compute_inverse_binds, eval_actor_fk, Pose};

    #[test]
    fn bundled_nedo_weights_load_with_exact_param_count() {
        let w = nn::NedoWeights::bundled();
        assert_eq!(w.total_params(), 113_574);
        assert!(w.enc0_w.iter().all(|v| v.is_finite()));
        assert!(w.mlp0_w.iter().all(|v| v.is_finite()));
        assert!(w.dir2_w.iter().all(|v| v.is_finite()));
        assert!(w.scale2_w.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn nedo_cloak_drapes_stably_without_nan_or_penetration() {
        let weights = nn::NedoWeights::bundled();
        let inv = compute_inverse_binds(1.0);
        let actor = eval_actor_fk("hero", &Pose::identity(1.0), 1.0, &inv);
        let spec = GarmentSpec::with_defaults(GarmentKind::Cloak);
        let settings = SolverSettings::default();

        let mut inst = ClothInstance::new(0, &spec, &actor, &settings);
        let mut capsules = Vec::new();
        collider::build_actor_capsules(&actor, &actor, &mut capsules);
        let wind = WindSpec {
            dir: Vec3::new(0.4, 0.0, -1.0),
            speed: 2.0,
            gust: 0.3,
        };

        for step in 0..30 {
            let t = step as f32 * settings.dt;
            inst.step_substep(&weights, &actor, &capsules, &[], &wind, t, &settings);
        }

        // All positions finite, bounded, and strictly above floor
        for (i, p) in inst.positions.iter().enumerate() {
            assert!(p.is_finite(), "vertex {i} became non-finite: {p:?}");
            assert!(
                p.y >= settings.floor_y,
                "vertex {i} penetrated floor: {p:?}"
            );
            assert!(p.length() < 5.0, "vertex {i} diverged: {p:?}");
        }

        // Edge length preservation check (stretching shouldn't explode)
        let mut max_ratio = 0.0f32;
        for &[u, v] in &inst.geom.edges {
            let rest_len = (inst.geom.rest[v as usize] - inst.geom.rest[u as usize]).length();
            let cur_len = (inst.positions[v as usize] - inst.positions[u as usize]).length();
            max_ratio = max_ratio.max(cur_len / rest_len.max(1e-5));
        }
        assert!(
            max_ratio < 1.35,
            "cloth over-stretched unexpectedly: max edge ratio = {max_ratio}"
        );
    }
}
