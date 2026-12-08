//! High-level NeDO cloth time-stepper and multi-actor scene simulator.

use glam::Vec3;
use misen_core::{GarmentSpec, StageIR, WindSpec};
use misen_rig::{EvaluatedActor, SceneEvaluator, SkinnedVertex, STAGE_ROOT_BONE};

use crate::collider::{
    build_actor_capsules, project_penetrations, query_contacts, BoxObstacle, CapsuleCollider,
};
use crate::energy::{
    compute_energy_gradient, ClothGeometry, ClothMaterial, ContactPlane, PhysicsParams,
};
use crate::nn::{nedo_forward, MeshGraph, NedoHistory, NedoWeights, NedoWorkspace};
use crate::presets::{generate_garment, PinBinding};

/// Material ID reserved for NeDO cloth in `mrt_clay.wgsl` (4u is studio cyclorama floor).
pub const CLOTH_MAT_ID: u32 = 5;

#[derive(Debug, Clone, Copy)]
pub struct SolverSettings {
    pub iterations: usize,
    pub dt: f32,
    pub warmup_seconds: f32,
    pub floor_y: f32,
    pub projection_margin: f32,
}

impl Default for SolverSettings {
    fn default() -> Self {
        Self {
            iterations: 5,
            dt: 1.0 / 180.0,
            warmup_seconds: 0.28,
            floor_y: 0.006,
            projection_margin: 0.005,
        }
    }
}

pub struct ClothInstance {
    pub actor_index: usize,
    pub grey: f32,
    pub geom: ClothGeometry,
    pub graph: MeshGraph,
    pub material: ClothMaterial,
    pub physics: PhysicsParams,
    pub pinned: Vec<bool>,
    pub bindings: Vec<PinBinding>,

    pub positions: Vec<Vec3>,
    pub velocity: Vec<Vec3>,
    pub prev_velocity: Vec<Vec3>,
    pub history: NedoHistory,

    // Scratch buffers
    inertial: Vec<Vec3>,
    candidate: Vec<Vec3>,
    gradient: Vec<Vec3>,
    raw_grad: Vec<Vec3>,
    update: Vec<Vec3>,
    contacts: Vec<ContactPlane>,
    normals: Vec<Vec3>,
    ws: NedoWorkspace,
}

impl ClothInstance {
    pub fn new(
        actor_index: usize,
        spec: &GarmentSpec,
        init_actor: &EvaluatedActor,
        settings: &SolverSettings,
    ) -> Self {
        let gen = generate_garment(spec, init_actor);
        let stiffness = spec.stiffness.clamp(0.2, 4.0);
        let material = ClothMaterial {
            tri_ke: 10.0 * stiffness,
            tri_ka: 20.0 * stiffness,
            edge_ke: 1.5e-3 * stiffness,
            ..ClothMaterial::default()
        };
        let physics = PhysicsParams {
            dt: settings.dt,
            ..PhysicsParams::default()
        };
        let n = gen.rest.len();
        let geom = ClothGeometry::build(gen.rest.clone(), gen.faces, &material);
        let graph = MeshGraph::build(n, &geom.edges);

        Self {
            actor_index,
            grey: spec.grey.clamp(0.08, 0.98),
            geom,
            graph,
            material,
            physics,
            pinned: gen.pinned,
            bindings: gen.bindings,
            positions: gen.rest,
            velocity: vec![Vec3::ZERO; n],
            prev_velocity: vec![Vec3::ZERO; n],
            history: NedoHistory::zeros(n),
            inertial: vec![Vec3::ZERO; n],
            candidate: vec![Vec3::ZERO; n],
            gradient: vec![Vec3::ZERO; n],
            raw_grad: vec![Vec3::ZERO; n],
            update: vec![Vec3::ZERO; n],
            contacts: vec![ContactPlane::default(); n],
            normals: vec![Vec3::Y; n],
            ws: NedoWorkspace::new(n),
        }
    }

    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn index_count(&self) -> usize {
        self.geom.faces.len() * 3
    }

    /// Advance one physics substep using NeDO learned iterations + interleaved penetration projection.
    #[allow(clippy::too_many_arguments)]
    pub fn step_substep(
        &mut self,
        weights: &NedoWeights,
        actor: &EvaluatedActor,
        capsules: &[CapsuleCollider],
        boxes: &[BoxObstacle],
        wind: &WindSpec,
        world_t: f32,
        settings: &SolverSettings,
    ) {
        let n = self.positions.len();
        let dt = self.physics.dt;
        let damping = (-self.physics.damping_rate * dt).exp();
        let vel_scale = dt * damping;
        let gravity_step = self.physics.gravity * dt * dt;

        // 1. Adaptive inertial prediction matching `nedo/solver/solver.py::_predict_step`
        for i in 0..n {
            let v = self.velocity[i];
            let inert = self.positions[i] + v * vel_scale;
            self.inertial[i] = inert;
            let dy = ((self.prev_velocity[i].y - v.y) * dt).clamp(0.0, gravity_step);
            self.candidate[i] = Vec3::new(inert.x, inert.y - dy, inert.z);
        }

        // Apply exact pin targets to inertial & candidate
        for bind in &self.bindings {
            let target = bind.eval_world(actor);
            self.inertial[bind.vertex] = target;
            self.candidate[bind.vertex] = target;
        }

        // Query contacts at current step start
        query_contacts(
            &self.positions,
            &self.pinned,
            capsules,
            boxes,
            self.physics.body_contact_radius * 2.5,
            settings.floor_y,
            &mut self.contacts,
        );

        // Interleave initial penetration projection on candidate
        project_penetrations(
            &mut self.candidate,
            &self.pinned,
            capsules,
            boxes,
            settings.floor_y,
            settings.projection_margin,
        );

        // 2. NeDO neural optimization iterations
        for _ in 0..settings.iterations {
            compute_energy_gradient(
                &self.geom,
                &self.material,
                &self.physics,
                wind,
                world_t,
                &self.candidate,
                &self.inertial,
                &self.positions,
                &self.contacts,
                &mut self.gradient,
            );

            let new_log_scale = nedo_forward(
                weights,
                &self.graph,
                &self.gradient,
                &self.history,
                &self.pinned,
                &mut self.ws,
                &mut self.raw_grad,
                &mut self.update,
            );

            for i in 0..n {
                if !self.pinned[i] {
                    // Safety clamp against extreme sudden motion spikes
                    let u = self.update[i].clamp_length_max(0.04);
                    self.candidate[i] += u;
                }
            }

            // Re-enforce pins & project out of body capsules / floor (DAT analog)
            for bind in &self.bindings {
                self.candidate[bind.vertex] = bind.eval_world(actor);
            }
            project_penetrations(
                &mut self.candidate,
                &self.pinned,
                capsules,
                boxes,
                settings.floor_y,
                settings.projection_margin,
            );

            // Update NeDO history using actual constrained displacement
            for i in 0..n {
                self.history.last_gradient[i] = self.raw_grad[i];
                // Compute effective update from previous candidate is approximated by update_out
                // (for non-penetrating vertices they are identical)
                self.history.last_update[i] = if self.pinned[i] {
                    Vec3::ZERO
                } else {
                    self.update[i].clamp_length_max(0.04)
                };
            }
            self.history.log_scale = new_log_scale;
        }

        // 3. Finalize velocity & positions
        let inv_dt = 1.0 / dt;
        for i in 0..n {
            let new_v = ((self.candidate[i] - self.positions[i]) * inv_dt).clamp_length_max(15.0);
            self.prev_velocity[i] = self.velocity[i];
            self.velocity[i] = new_v;
            self.positions[i] = self.candidate[i];
        }
    }

    pub fn recompute_normals(&mut self) {
        self.normals.fill(Vec3::ZERO);
        for &[i, j, k] in &self.geom.faces {
            let a = self.positions[i as usize];
            let b = self.positions[j as usize];
            let c = self.positions[k as usize];
            let n = (b - a).cross(c - a);
            self.normals[i as usize] += n;
            self.normals[j as usize] += n;
            self.normals[k as usize] += n;
        }
        for n in &mut self.normals {
            let len = n.length();
            *n = if len > 1e-8 { *n / len } else { Vec3::Y };
        }
    }

    pub fn write_skinned_vertices(&mut self, out_verts: &mut Vec<SkinnedVertex>) {
        self.recompute_normals();
        let color = [self.grey, self.grey, self.grey];
        for (p, n) in self.positions.iter().zip(self.normals.iter()) {
            out_verts.push(SkinnedVertex {
                pos: p.to_array(),
                normal: n.to_array(),
                color,
                joints: [STAGE_ROOT_BONE, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
                mat_id: CLOTH_MAT_ID,
                _pad: [0; 3],
            });
        }
    }
}

/// Manages all NeDO cloth instances across a Misen scene.
pub struct SceneClothSimulator {
    weights: NedoWeights,
    settings: SolverSettings,
    wind: WindSpec,
    boxes: Vec<BoxObstacle>,
    instances: Vec<ClothInstance>,
    prev_actors: Vec<EvaluatedActor>,
    capsules_scratch: Vec<CapsuleCollider>,
    current_t: f32,
}

impl SceneClothSimulator {
    /// Returns `None` if no actor in the scene wears any garment (zero overhead!).
    pub fn from_scene(
        ir: &StageIR,
        eval: &SceneEvaluator,
        settings: SolverSettings,
    ) -> Option<Self> {
        let has_any = ir.actors.iter().any(|a| !a.garments.is_empty());
        if !has_any {
            return None;
        }
        let init_actors = eval.eval_actors_at(0.0);
        let mut instances = Vec::new();
        for (actor_idx, actor_spec) in ir.actors.iter().enumerate() {
            if let Some(eval) = init_actors.get(actor_idx) {
                for garment in &actor_spec.garments {
                    instances.push(ClothInstance::new(actor_idx, garment, eval, &settings));
                }
            }
        }
        if instances.is_empty() {
            return None;
        }
        let boxes = ir.stage.boxes.iter().map(BoxObstacle::from_spec).collect();
        let mut sim = Self {
            weights: NedoWeights::bundled(),
            settings,
            wind: ir.stage.wind,
            boxes,
            instances,
            prev_actors: init_actors,
            capsules_scratch: Vec::with_capacity(32),
            current_t: 0.0,
        };
        sim.warmup();
        Some(sim)
    }

    /// Pre-roll drape under gravity on the opening pose so frame 0 looks naturally settled.
    fn warmup(&mut self) {
        let steps = (self.settings.warmup_seconds / self.settings.dt).round() as usize;
        self.capsules_scratch.clear();
        for a in &self.prev_actors {
            build_actor_capsules(a, a, &mut self.capsules_scratch);
        }
        for s in 0..steps {
            let t = -((steps - s) as f32) * self.settings.dt;
            for inst in &mut self.instances {
                let actor = &self.prev_actors[inst.actor_index];
                inst.step_substep(
                    &self.weights,
                    actor,
                    &self.capsules_scratch,
                    &self.boxes,
                    &self.wind,
                    t,
                    &self.settings,
                );
            }
        }
        // Damp residual pre-roll velocities cleanly
        for inst in &mut self.instances {
            for v in &mut inst.velocity {
                *v *= 0.25;
            }
            for v in &mut inst.prev_velocity {
                *v *= 0.25;
            }
        }
    }

    pub fn total_vertices(&self) -> usize {
        self.instances.iter().map(ClothInstance::vertex_count).sum()
    }

    pub fn total_indices(&self) -> usize {
        self.instances.iter().map(ClothInstance::index_count).sum()
    }

    /// Static index buffer concatenated across all cloth instances.
    pub fn build_indices(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.total_indices());
        let mut base = 0u32;
        for inst in &self.instances {
            for &[i, j, k] in &inst.geom.faces {
                out.push(base + i);
                out.push(base + j);
                out.push(base + k);
            }
            base += inst.vertex_count() as u32;
        }
        out
    }

    /// Advance cloth physics monotonically from `current_t` to `target_world_t`.
    pub fn step_to(&mut self, eval: &SceneEvaluator, target_world_t: f32) {
        let target_t = target_world_t.max(0.0);
        if target_t <= self.current_t + 1e-6 {
            return;
        }
        let delta = target_t - self.current_t;
        let steps = ((delta / self.settings.dt).ceil() as usize).clamp(1, 240);
        let sub_dt = delta / steps as f32;

        for s in 1..=steps {
            let t = self.current_t + sub_dt * s as f32;
            let actors = eval.eval_actors_at(t);
            self.capsules_scratch.clear();
            for (cur, prev) in actors.iter().zip(self.prev_actors.iter()) {
                build_actor_capsules(cur, prev, &mut self.capsules_scratch);
            }
            for inst in &mut self.instances {
                inst.physics.dt = sub_dt;
                let actor = &actors[inst.actor_index];
                inst.step_substep(
                    &self.weights,
                    actor,
                    &self.capsules_scratch,
                    &self.boxes,
                    &self.wind,
                    t,
                    &self.settings,
                );
            }
            self.prev_actors = actors;
        }
        self.current_t = target_t;
    }

    /// Pack all cloth meshes into `SkinnedVertex` buffer ready for `wgpu` rendering.
    pub fn build_vertices(&mut self, out: &mut Vec<SkinnedVertex>) {
        out.clear();
        out.reserve(self.total_vertices());
        for inst in &mut self.instances {
            inst.write_skinned_vertices(out);
        }
    }
}
