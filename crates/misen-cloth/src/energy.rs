//! Exact analytical incremental potential gradients matching `nedo/energy/kernels.py`
//! and `nedo/energy/contact.py`, plus lightweight aerodynamic wind force gradients.

use glam::Vec3;
use misen_core::WindSpec;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub struct ClothMaterial {
    pub density: f32,    // kg/m^2 (NeDO default: 0.2)
    pub tri_ke: f32,     // N/m (NeDO default: 10.0)
    pub tri_ka: f32,     // N/m (NeDO default: 20.0)
    pub edge_ke: f32,    // Bending stiffness (NeDO default: 1e-3)
    pub friction: f32,   // Body contact friction (NeDO default: 0.6)
    pub drag_coeff: f32, // Aerodynamic drag coefficient
}

impl Default for ClothMaterial {
    fn default() -> Self {
        Self {
            density: 0.2,
            tri_ke: 10.0,
            tri_ka: 20.0,
            edge_ke: 1.5e-3,
            friction: 0.55,
            drag_coeff: 0.25,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PhysicsParams {
    pub dt: f32,
    pub gravity: f32,
    pub damping_rate: f32,
    pub body_contact_radius: f32,
    pub body_contact_stiffness: f32,
    pub friction_eps: f32,
}

impl Default for PhysicsParams {
    fn default() -> Self {
        Self {
            dt: 1.0 / 300.0,
            gravity: 9.81,
            damping_rate: 1.2,
            body_contact_radius: 0.008,
            body_contact_stiffness: 1000.0,
            friction_eps: 0.01,
        }
    }
}

/// Precomputed rest geometry matching `nedo/model.py::ModelBuilder`.
#[derive(Debug, Clone)]
pub struct ClothGeometry {
    pub rest: Vec<Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub edges: Vec<[u32; 2]>,
    pub dm_inv: Vec<[f32; 4]>, // [dm00, dm01, dm10, dm11]
    pub face_area: Vec<f32>,
    pub vertex_mass: Vec<f32>,
    pub hinges: Vec<[u32; 4]>, // [opp0, opp1, shared0, shared1]
    pub bending_weight: Vec<f32>,
}

impl ClothGeometry {
    pub fn build(rest: Vec<Vec3>, faces: Vec<[u32; 3]>, material: &ClothMaterial) -> Self {
        let num_verts = rest.len();
        let num_faces = faces.len();

        let mut dm_inv = Vec::with_capacity(num_faces);
        let mut face_area = Vec::with_capacity(num_faces);
        let mut vertex_area = vec![0.0f32; num_verts];

        for &[i, j, k] in &faces {
            let p0 = rest[i as usize];
            let p1 = rest[j as usize];
            let p2 = rest[k as usize];
            let first = p1 - p0;
            let second = p2 - p0;
            let cross = first.cross(second);
            let area = (0.5 * cross.length()).max(1e-8);
            face_area.push(area);
            vertex_area[i as usize] += area / 3.0;
            vertex_area[j as usize] += area / 3.0;
            vertex_area[k as usize] += area / 3.0;

            let basis0 = first.normalize_or_zero();
            let normal = cross.normalize_or_zero();
            let basis1 = normal.cross(basis0).normalize_or_zero();

            // dm = [[basis0.first, basis0.second], [basis1.first, basis1.second]]
            let d00 = basis0.dot(first);
            let d01 = basis0.dot(second);
            let d10 = basis1.dot(first);
            let d11 = basis1.dot(second);
            let det = d00 * d11 - d01 * d10;
            let inv_det = if det.abs() > 1e-12 { 1.0 / det } else { 0.0 };
            dm_inv.push([d11 * inv_det, -d01 * inv_det, -d10 * inv_det, d00 * inv_det]);
        }

        let vertex_mass: Vec<f32> = vertex_area
            .into_iter()
            .map(|a| (a * material.density).max(1e-5))
            .collect();

        // Build unique edges & interior dihedral hinges deterministically
        type IncidentList = Vec<(u32, u32, u32)>;
        let mut edge_faces: BTreeMap<(u32, u32), IncidentList> = BTreeMap::new();
        for &[i, j, k] in &faces {
            for (a, b, opp) in [(i, j, k), (j, k, i), (k, i, j)] {
                let key = if a < b { (a, b) } else { (b, a) };
                edge_faces.entry(key).or_default().push((a, b, opp));
            }
        }

        let mut edges = Vec::with_capacity(edge_faces.len());
        let mut hinges = Vec::new();
        let mut bending_weight = Vec::new();

        for ((u, v), incident) in edge_faces {
            edges.push([u, v]);
            if incident.len() == 2 {
                // Consistent orientation: (opp0, opp1, shared0, shared1)
                let (a0, b0, opp0) = incident[0];
                let (_, _, opp1) = incident[1];
                let shared0 = a0;
                let shared1 = b0;
                let rest_len = (rest[shared1 as usize] - rest[shared0 as usize]).length();
                hinges.push([opp0, opp1, shared0, shared1]);
                bending_weight.push(material.edge_ke * rest_len);
            }
        }

        Self {
            rest,
            faces,
            edges,
            dm_inv,
            face_area,
            vertex_mass,
            hinges,
            bending_weight,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ContactPlane {
    pub active: bool,
    pub point: Vec3,
    pub displacement: Vec3,
    pub normal: Vec3,
}

#[inline]
pub fn contact_potential(distance: f32, radius: f32, stiffness: f32) -> (f32, f32) {
    let penetration = (radius - distance).max(0.0);
    let load = stiffness * (penetration / radius) * penetration;
    (load * penetration / 3.0, load)
}

#[inline]
pub fn friction_work_grad(relative: Vec3, normal: Vec3, mu_load: f32, epsilon: f32) -> Vec3 {
    let tangent = relative - relative.dot(normal) * normal;
    let distance = tangent.length();
    if distance <= 1e-12 || mu_load <= 0.0 {
        return Vec3::ZERO;
    }
    let ratio = (distance / epsilon).min(1.0);
    let derivative = if distance < epsilon {
        mu_load * ratio * (2.0 - ratio)
    } else {
        mu_load
    };
    let mut grad = derivative * (tangent / distance);
    grad -= grad.dot(normal) * normal;
    grad
}

#[inline]
fn normal_derivative(normal: Vec3, length: f32, gradient: Vec3) -> Vec3 {
    (gradient - normal * normal.dot(gradient)) / length
}

/// Evaluate analytical gradient of the NeDO implicit Euler incremental potential + aerodynamic wind.
#[allow(clippy::too_many_arguments)]
pub fn compute_energy_gradient(
    geom: &ClothGeometry,
    material: &ClothMaterial,
    physics: &PhysicsParams,
    wind: &WindSpec,
    world_t: f32,
    x: &[Vec3],
    inertial: &[Vec3],
    current: &[Vec3],
    contacts: &[ContactPlane],
    grad_out: &mut [Vec3],
) {
    let n = x.len();
    let inv_dt2 = 1.0 / (physics.dt * physics.dt);
    let inv_dt = 1.0 / physics.dt;
    let eps = physics.friction_eps * physics.dt;

    // 1. Per-vertex inertia, gravity, and body contact/friction gradients
    for i in 0..n {
        let m = geom.vertex_mass[i];
        let mut g = m * (x[i] - inertial[i]) * inv_dt2;
        g.y += physics.gravity * m;

        let c = contacts[i];
        if c.active {
            let gap = (x[i] - c.point).dot(c.normal);
            let (_, load) = contact_potential(
                gap,
                physics.body_contact_radius,
                physics.body_contact_stiffness,
            );
            if load > 0.0 {
                g -= load * c.normal;
                let rel = x[i] - current[i] - c.displacement;
                g += friction_work_grad(rel, c.normal, material.friction * load, eps);
            }
        }
        grad_out[i] = g;
    }

    // 2. Stretching & shear gradient (exact `nedo/energy/kernels.py::stretching`)
    let mu = material.tri_ke;
    let bulk = material.tri_ka + material.tri_ke;
    let slope = (bulk * (1e-10 - 1.0) - mu) / 2e-10;

    let wind_dir = wind.dir.normalize_or_zero();
    let has_wind = wind.speed.abs() > 1e-4 && wind_dir.length_squared() > 0.5;

    for (f_idx, &[i, j, k]) in geom.faces.iter().enumerate() {
        let ii = i as usize;
        let jj = j as usize;
        let kk = k as usize;
        let a = x[jj] - x[ii];
        let b = x[kk] - x[ii];
        let [dm00, dm01, dm10, dm11] = geom.dm_inv[f_idx];
        let area = geom.face_area[f_idx];

        let f0 = a * dm00 + b * dm10;
        let f1 = a * dm01 + b * dm11;
        let cross = f0.cross(f1);
        let det = cross.dot(cross);
        let ratio = det.max(1e-20).sqrt();
        let derivative = if det < 1e-20 {
            slope
        } else {
            (bulk * (ratio - 1.0) - mu) / (2.0 * ratio)
        };
        let p0 = area * (mu * f0 + 2.0 * derivative * f1.cross(cross));
        let p1 = area * (mu * f1 + 2.0 * derivative * cross.cross(f0));
        let g1 = p0 * dm00 + p1 * dm01;
        let g2 = p0 * dm10 + p1 * dm11;

        grad_out[ii] += -g1 - g2;
        grad_out[jj] += g1;
        grad_out[kk] += g2;

        // 2b. Aerodynamic wind & air drag (smooth gradient injection: -force)
        if has_wind || material.drag_coeff > 0.0 {
            let tri_n = a.cross(b);
            let tri_len = tri_n.length();
            if tri_len > 1e-7 {
                let n_hat = tri_n / tri_len;
                let cur_area = 0.5 * tri_len;
                let center = (x[ii] + x[jj] + x[kk]) * (1.0 / 3.0);
                let v_face =
                    ((x[ii] - current[ii]) + (x[jj] - current[jj]) + (x[kk] - current[kk]))
                        * (inv_dt / 3.0);

                let wind_vel = if has_wind {
                    // Spatially varying gust so cloth ripples organically instead of rigid sheet
                    let phase = world_t * 3.1 + center.x * 2.4 + center.y * 1.9 + center.z * 2.1;
                    let gust =
                        1.0 + wind.gust * (0.65 * phase.sin() + 0.35 * (phase * 1.73 + 1.1).cos());
                    let swirl =
                        Vec3::new(0.0, 0.14 * (phase * 0.85).cos(), 0.12 * (phase * 1.2).sin());
                    wind_dir * (wind.speed * gust.max(0.0)) + swirl * wind.speed
                } else {
                    Vec3::ZERO
                };

                let v_rel = wind_vel - v_face;
                let vn = v_rel.dot(n_hat);
                let speed_rel = v_rel.length().min(12.0);
                // Normal pressure + mild tangential drag (clamped to keep forces well-conditioned)
                let f_aero = (n_hat * (vn * speed_rel * 0.45) + v_rel * (speed_rel * 0.08))
                    * (cur_area * material.drag_coeff);
                let g_aero = -(f_aero / 3.0);
                grad_out[ii] += g_aero;
                grad_out[jj] += g_aero;
                grad_out[kk] += g_aero;
            }
        }
    }

    // 3. Dihedral bending gradient (exact `nedo/energy/kernels.py::bending`)
    for (h_idx, &[i, j, k, l]) in geom.hinges.iter().enumerate() {
        let x0 = x[i as usize];
        let x1 = x[j as usize];
        let x2 = x[k as usize];
        let x3 = x[l as usize];
        let weight = geom.bending_weight[h_idx];

        let a = x2 - x0;
        let b = x3 - x0;
        let c = x3 - x1;
        let d = x2 - x1;
        let first = a.cross(b);
        let second = c.cross(d);
        let edge = x3 - x2;
        let al = first.length();
        let bl = second.length();
        let el = edge.length();

        if al >= 1e-6 && bl >= 1e-6 && el >= 1e-6 {
            let n1 = first / al;
            let n2 = second / bl;
            let tangent = edge / el;
            let cross = n1.cross(n2);
            let cosine = n1.dot(n2);
            let sine = tangent.dot(cross);
            let angle = sine.atan2(cosine);
            let denom = (cosine * cosine + sine * sine).max(1e-12);
            let scale = weight * angle / denom;
            let dc = -sine * scale;
            let ds = cosine * scale;

            let g1 = normal_derivative(n1, al, dc * n2 + ds * n2.cross(tangent));
            let g2 = normal_derivative(n2, bl, dc * n1 + ds * tangent.cross(n1));
            let ge = normal_derivative(tangent, el, ds * cross);

            let ga = b.cross(g1);
            let gb = g1.cross(a);
            let gc = d.cross(g2);
            let gd = g2.cross(c);

            grad_out[i as usize] += -ga - gb;
            grad_out[j as usize] += -gc - gd;
            grad_out[k as usize] += ga + gd - ge;
            grad_out[l as usize] += gb + gc + ge;
        }
    }
}
