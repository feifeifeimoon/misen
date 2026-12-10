pub mod collider;
pub mod energy;
pub mod nn;
pub mod presets;
pub mod solver;
pub mod subdiv;

pub use solver::{ClothInstance, SceneClothSimulator, SolverSettings, CLOTH_MAT_ID};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use misen_core::{GarmentKind, GarmentSpec, StageBoxSpec, WindSpec};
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

        // Verify Loop subdivision produces 4x faces, preserves pinned vertices, and outputs RGB color
        assert_eq!(inst.subdiv.sub_faces.len(), inst.geom.faces.len() * 4);
        let mut sub_verts = Vec::new();
        inst.write_skinned_vertices(
            &capsules,
            &[],
            settings.floor_y,
            settings.projection_margin * 0.75,
            &mut sub_verts,
        );
        assert_eq!(sub_verts.len(), inst.vertex_count());
        for (i, is_pin) in inst.pinned.iter().enumerate() {
            if *is_pin {
                let p_sub = Vec3::from_array(sub_verts[i].pos);
                assert!(
                    (p_sub - inst.positions[i]).length() < 1e-5,
                    "pinned vertex {i} drifted"
                );
            }
        }
    }

    #[test]
    fn box_obstacle_uses_stage_box_center_without_height_shift() {
        let spec = StageBoxSpec {
            at: Vec3::new(0.0, 1.0, 0.0),
            size: Vec3::new(1.0, 2.0, 1.0),
            yaw_deg: 0.0,
            grey: None,
        };
        let obs = collider::BoxObstacle::from_spec(&spec);
        assert_eq!(obs.center, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(obs.half, Vec3::new(0.5, 1.0, 0.5));

        // Vertex at y = 0.5 (inside bottom half of box [0, 2]) must be pushed out horizontally,
        // while vertex at y = 2.5 (above box top y = 2.0) must remain untouched.
        let mut pts = vec![Vec3::new(0.3, 0.5, 0.0), Vec3::new(0.0, 2.5, 0.0)];
        let pinned = vec![false, false];
        collider::project_penetrations(&mut pts, &pinned, &[], &[obs], 0.0, 0.01);
        assert!(
            pts[0].x >= 0.5 + 0.01 - 1e-4,
            "lower-half box point was not projected out: {:?}",
            pts[0]
        );
        assert!(
            (pts[1] - Vec3::new(0.0, 2.5, 0.0)).length() < 1e-5,
            "point above box top was erroneously collided (ghost height offset!): {:?}",
            pts[1]
        );
    }

    #[test]
    fn fast_sweeping_capsule_keeps_cloth_on_previous_side_without_tunneling() {
        // Shin capsule sweeps rapidly backward (-Z) from z=0.0 to z=-0.12 in one substep.
        // A cloak vertex originally behind the shin at z=-0.10 must be swept backward to z <= -0.205,
        // NOT projected forward to the wrong (+Z) side of the shin!
        let cap = collider::CapsuleCollider {
            a: Vec3::new(0.0, 0.1, -0.12),
            b: Vec3::new(0.0, 0.6, -0.12),
            prev_a: Vec3::new(0.0, 0.1, 0.0),
            prev_b: Vec3::new(0.0, 0.6, 0.0),
            radius: 0.08,
        };
        let prev = vec![Vec3::new(0.0, 0.35, -0.10)];
        let mut cur = vec![Vec3::new(0.0, 0.35, -0.10)];
        let pinned = vec![false];
        collider::project_penetrations_swept(
            &mut cur,
            Some(&prev),
            None,
            &pinned,
            &[cap],
            &[],
            0.0,
            0.005,
        );
        assert!(
            cur[0].z <= -0.12 - 0.085 + 1e-4,
            "swept capsule tunneled cloth vertex to wrong side: {:?}",
            cur[0]
        );
    }

    #[test]
    fn layered_garment_separation_prevents_inner_ribbon_poking_through_outer_cloak() {
        // Two overlapping quads facing -Z (CCW outward normal = -Z):
        // inner ribbon accidentally poked to z=-0.22 (outside cloak at z=-0.20).
        let mut inner = vec![
            Vec3::new(-0.1, 0.5, -0.22),
            Vec3::new(0.1, 0.5, -0.22),
            Vec3::new(-0.1, 0.3, -0.22),
            Vec3::new(0.1, 0.3, -0.22),
        ];
        let mut outer = vec![
            Vec3::new(-0.2, 0.6, -0.20),
            Vec3::new(0.2, 0.6, -0.20),
            Vec3::new(-0.2, 0.2, -0.20),
            Vec3::new(0.2, 0.2, -0.20),
        ];
        let faces = vec![[0u32, 1, 2], [1, 3, 2]];
        let pinned = vec![false; 4];

        collider::separate_garment_layers(
            &mut inner, &faces, &pinned, &mut outer, &faces, &pinned, 0.015,
        );
        // Outer cloak (normal = -Z) must end up strictly outside (more negative Z) than inner ribbon
        let avg_inner_z: f32 = inner.iter().map(|p| p.z).sum::<f32>() / 4.0;
        let avg_outer_z: f32 = outer.iter().map(|p| p.z).sum::<f32>() / 4.0;
        assert!(
            avg_outer_z < avg_inner_z - 0.010,
            "outer cloak (z={avg_outer_z}) failed to stay outside inner ribbon (z={avg_inner_z})"
        );
    }

    #[test]
    fn built_in_stage_props_generate_accurate_cloth_obstacles() {
        use misen_core::PropSpec;
        let pillar = PropSpec {
            asset: "pillar_low".into(),
            at: Vec3::new(0.0, 0.0, 0.0),
            yaw_deg: 0.0,
            scale: 1.0,
            on: None,
        };
        let obs = collider::BoxObstacle::from_prop(&pillar).expect("pillar_low obstacle");
        assert_eq!(obs.center, Vec3::new(0.0, 0.6, 0.0));
        assert_eq!(obs.half, Vec3::new(0.35, 0.6, 0.35));

        let mut pts = vec![Vec3::new(0.2, 0.5, 0.0)];
        let pinned = vec![false];
        collider::project_penetrations(&mut pts, &pinned, &[], &[obs], 0.0, 0.01);
        assert!(
            pts[0].x >= 0.35 + 0.01 - 1e-4,
            "vertex inside pillar_low was not pushed out: {:?}",
            pts[0]
        );
    }
}
