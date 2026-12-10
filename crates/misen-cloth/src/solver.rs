//! High-level NeDO cloth time-stepper and multi-actor scene simulator.

use glam::Vec3;
use misen_core::{GarmentKind, GarmentSpec, StageIR, WindSpec};
use misen_rig::{EvaluatedActor, SceneEvaluator, SkinnedVertex, STAGE_ROOT_BONE};

use crate::collider::{
    build_actor_capsules, project_penetrations_swept_with_scratch, query_contacts,
    separate_garment_layers, BoxObstacle, CapsuleCollider, ProjectionScratch,
};
use crate::energy::{
    compute_energy_gradient, ClothGeometry, ClothMaterial, ContactPlane, PhysicsParams,
};
use crate::nn::{nedo_forward, MeshGraph, NedoHistory, NedoWeights, NedoWorkspace};
use crate::presets::{chest_frame, generate_garment, pelvis_frame, PinBinding};
use crate::subdiv::LoopSubdivider;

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
    pub layer: u8,
    pub color: [f32; 3],
    pub geom: ClothGeometry,
    pub subdiv: LoopSubdivider,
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
    prev_candidate: Vec<Vec3>,
    gradient: Vec<Vec3>,
    raw_grad: Vec<Vec3>,
    update: Vec<Vec3>,
    contacts: Vec<ContactPlane>,
    sub_positions: Vec<Vec3>,
    sub_normals: Vec<Vec3>,
    proj_scratch: ProjectionScratch,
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
        let subdiv = LoopSubdivider::build(n, &geom.faces, &gen.pinned);
        let sub_n = subdiv.vertex_count();
        let graph = MeshGraph::build(n, &geom.edges);
        let color = spec.resolved_color().map(|c| c.clamp(0.02, 0.98));
        let layer = match spec.kind {
            GarmentKind::Skirt => 0,
            GarmentKind::Ribbon => 1,
            GarmentKind::Cloak => 2,
        };

        Self {
            actor_index,
            layer,
            color,
            geom,
            subdiv,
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
            prev_candidate: vec![Vec3::ZERO; n],
            gradient: vec![Vec3::ZERO; n],
            raw_grad: vec![Vec3::ZERO; n],
            update: vec![Vec3::ZERO; n],
            contacts: vec![ContactPlane::default(); n],
            sub_positions: Vec::with_capacity(sub_n),
            sub_normals: vec![Vec3::Y; sub_n],
            proj_scratch: ProjectionScratch::default(),
            ws: NedoWorkspace::new(n),
        }
    }

    pub fn vertex_count(&self) -> usize {
        self.subdiv.vertex_count()
    }

    pub fn index_count(&self) -> usize {
        self.subdiv.index_count()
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

        // Apply exact pin targets to inertial & candidate (compute body frames once per substep)
        let c_frame = chest_frame(actor);
        let p_frame = pelvis_frame(actor);
        for bind in &self.bindings {
            let target = bind.eval_world_cached(&c_frame, &p_frame);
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

        // Interleave initial swept penetration projection on candidate (uses previous positions & edges)
        project_penetrations_swept_with_scratch(
            &mut self.candidate,
            Some(&self.positions),
            Some(&self.geom.edges),
            &self.pinned,
            capsules,
            boxes,
            settings.floor_y,
            settings.projection_margin,
            &mut self.proj_scratch,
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

            self.prev_candidate.copy_from_slice(&self.candidate);

            for i in 0..n {
                if !self.pinned[i] {
                    // Safety clamp against extreme sudden motion spikes
                    let u = self.update[i].clamp_length_max(0.04);
                    self.candidate[i] += u;
                }
            }

            // Project out of body capsules / floor / boxes with prev-side coherency & edge anti-slicing
            project_penetrations_swept_with_scratch(
                &mut self.candidate,
                Some(&self.positions),
                Some(&self.geom.edges),
                &self.pinned,
                capsules,
                boxes,
                settings.floor_y,
                settings.projection_margin,
                &mut self.proj_scratch,
            );

            // Update NeDO history using actual post-projection displacement
            for i in 0..n {
                self.history.last_gradient[i] = self.raw_grad[i];
                self.history.last_update[i] = if self.pinned[i] {
                    Vec3::ZERO
                } else {
                    self.candidate[i] - self.prev_candidate[i]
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

    pub fn evaluate_subdivided(
        &mut self,
        capsules: &[CapsuleCollider],
        boxes: &[BoxObstacle],
        floor_y: f32,
        margin: f32,
    ) {
        self.subdiv
            .evaluate(&self.positions, &mut self.sub_positions);
        project_penetrations_swept_with_scratch(
            &mut self.sub_positions,
            None,
            None,
            &self.subdiv.sub_pinned,
            capsules,
            boxes,
            floor_y,
            margin,
            &mut self.proj_scratch,
        );
    }

    pub fn emit_subdivided_vertices(&mut self, out_verts: &mut Vec<SkinnedVertex>) {
        self.subdiv
            .recompute_normals(&self.sub_positions, &mut self.sub_normals);
        let color = self.color;
        for (p, n) in self.sub_positions.iter().zip(self.sub_normals.iter()) {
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

    pub fn write_skinned_vertices(
        &mut self,
        capsules: &[CapsuleCollider],
        boxes: &[BoxObstacle],
        floor_y: f32,
        margin: f32,
        out_verts: &mut Vec<SkinnedVertex>,
    ) {
        self.evaluate_subdivided(capsules, boxes, floor_y, margin);
        self.emit_subdivided_vertices(out_verts);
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
        let mut boxes: Vec<BoxObstacle> =
            ir.stage.boxes.iter().map(BoxObstacle::from_spec).collect();
        boxes.extend(ir.stage.props.iter().filter_map(BoxObstacle::from_prop));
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
            self.resolve_inter_garment_coarse();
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

    /// Static index buffer concatenated across all cloth instances (Loop-subdivided).
    pub fn build_indices(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.total_indices());
        let mut base = 0u32;
        for inst in &self.instances {
            for &[i, j, k] in &inst.subdiv.sub_faces {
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
        // Allow up to 6s of monotonic catch-up at 180Hz (handles 3x3 contact sheets on 24s-48s scenes cleanly)
        let steps = ((delta / self.settings.dt).ceil() as usize).clamp(1, 1080);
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
            self.resolve_inter_garment_coarse();
            self.prev_actors = actors;
        }
        self.current_t = target_t;
    }

    /// Resolve cloth-to-cloth layering collisions between garments worn by the same actor
    /// (e.g. cloak over skirt/ribbon), then re-enforce body capsule clearance.
    fn resolve_inter_garment_coarse(&mut self) {
        let count = self.instances.len();
        if count < 2 {
            return;
        }
        let mut any_pair = false;
        for a in 0..count {
            for b in (a + 1)..count {
                if self.instances[a].actor_index != self.instances[b].actor_index {
                    continue;
                }
                any_pair = true;
                let (left, right) = self.instances.split_at_mut(b);
                let ia = &mut left[a];
                let ib = &mut right[0];
                let (inner, outer) = if ia.layer <= ib.layer {
                    (ia, ib)
                } else {
                    (ib, ia)
                };
                separate_garment_layers(
                    &mut inner.positions,
                    &inner.geom.faces,
                    &inner.pinned,
                    &mut outer.positions,
                    &outer.geom.faces,
                    &outer.pinned,
                    0.014,
                );
            }
        }
        if any_pair {
            let floor_y = self.settings.floor_y;
            let margin = self.settings.projection_margin;
            for inst in &mut self.instances {
                project_penetrations_swept_with_scratch(
                    &mut inst.positions,
                    None,
                    Some(&inst.geom.edges),
                    &inst.pinned,
                    &self.capsules_scratch,
                    &self.boxes,
                    floor_y,
                    margin,
                    &mut inst.proj_scratch,
                );
            }
        }
    }

    /// Pack all Loop-subdivided cloth meshes into `SkinnedVertex` buffer ready for `wgpu` rendering.
    pub fn build_vertices(&mut self, out: &mut Vec<SkinnedVertex>) {
        out.clear();
        out.reserve(self.total_vertices());
        let floor_y = self.settings.floor_y;
        let margin = self.settings.projection_margin * 0.75;
        for inst in &mut self.instances {
            inst.evaluate_subdivided(&self.capsules_scratch, &self.boxes, floor_y, margin);
        }
        // Final render-mesh cloth layering pass prevents any subdivided triangles from poking through
        let count = self.instances.len();
        if count >= 2 {
            for a in 0..count {
                for b in (a + 1)..count {
                    if self.instances[a].actor_index != self.instances[b].actor_index {
                        continue;
                    }
                    let (left, right) = self.instances.split_at_mut(b);
                    let ia = &mut left[a];
                    let ib = &mut right[0];
                    let (inner, outer) = if ia.layer <= ib.layer {
                        (ia, ib)
                    } else {
                        (ib, ia)
                    };
                    separate_garment_layers(
                        &mut inner.sub_positions,
                        &inner.subdiv.sub_faces,
                        &inner.subdiv.sub_pinned,
                        &mut outer.sub_positions,
                        &outer.subdiv.sub_faces,
                        &outer.subdiv.sub_pinned,
                        0.008,
                    );
                }
            }
            for inst in &mut self.instances {
                project_penetrations_swept_with_scratch(
                    &mut inst.sub_positions,
                    None,
                    None,
                    &inst.subdiv.sub_pinned,
                    &self.capsules_scratch,
                    &self.boxes,
                    floor_y,
                    margin,
                    &mut inst.proj_scratch,
                );
            }
        }
        for inst in &mut self.instances {
            inst.emit_subdivided_vertices(out);
        }
    }
}
