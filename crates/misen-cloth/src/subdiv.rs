//! Precomputed 1-level Loop subdivision stencil for smooth cloth rendering.
//!
//! Physics simulation runs on the fast coarse mesh (~300-450 vertices per garment),
//! while rendering evaluates this sparse linear stencil per frame (4x triangles)
//! with boundary-preserving cubic B-spline edges and exact pin preservation.

use glam::Vec3;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
enum EvenRule {
    Fixed(u32),
    Boundary {
        center: u32,
        b0: u32,
        b1: u32,
    },
    Interior {
        center: u32,
        nbr_start: u32,
        nbr_len: u16,
        beta: f32,
    },
}

#[derive(Debug, Clone, Copy)]
enum OddRule {
    Boundary(u32, u32),
    Interior(u32, u32, u32, u32),
}

#[derive(Debug, Clone)]
pub struct LoopSubdivider {
    even_rules: Vec<EvenRule>,
    even_nbrs: Vec<u32>,
    odd_rules: Vec<OddRule>,
    pub sub_faces: Vec<[u32; 3]>,
    pub sub_pinned: Vec<bool>,
}

impl LoopSubdivider {
    pub fn build(num_verts: usize, faces: &[[u32; 3]], pinned: &[bool]) -> Self {
        let mut edge_to_id: HashMap<(u32, u32), u32> = HashMap::with_capacity(faces.len() * 2);
        let mut edge_endpoints: Vec<(u32, u32)> = Vec::with_capacity(faces.len() * 2);
        let mut edge_opposites: Vec<Vec<u32>> = Vec::with_capacity(faces.len() * 2);

        let mut get_edge = |u: u32, v: u32, opp: u32| -> u32 {
            let key = if u < v { (u, v) } else { (v, u) };
            let id = *edge_to_id.entry(key).or_insert_with(|| {
                let next = edge_endpoints.len() as u32;
                edge_endpoints.push(key);
                edge_opposites.push(Vec::with_capacity(2));
                next
            });
            edge_opposites[id as usize].push(opp);
            id
        };

        let mut sub_faces = Vec::with_capacity(faces.len() * 4);
        let mut face_edges = Vec::with_capacity(faces.len());
        for &[a, b, c] in faces {
            let e_ab = get_edge(a, b, c);
            let e_bc = get_edge(b, c, a);
            let e_ca = get_edge(c, a, b);
            face_edges.push((a, b, c, e_ab, e_bc, e_ca));
        }

        let base_odd = num_verts as u32;
        for (a, b, c, e_ab, e_bc, e_ca) in face_edges {
            let ab = base_odd + e_ab;
            let bc = base_odd + e_bc;
            let ca = base_odd + e_ca;
            sub_faces.push([a, ab, ca]);
            sub_faces.push([b, bc, ab]);
            sub_faces.push([c, ca, bc]);
            sub_faces.push([ab, bc, ca]);
        }

        let num_edges = edge_endpoints.len();
        let mut all_nbrs: Vec<Vec<u32>> = vec![Vec::new(); num_verts];
        let mut bnd_nbrs: Vec<Vec<u32>> = vec![Vec::new(); num_verts];
        let mut odd_rules = Vec::with_capacity(num_edges);
        let mut sub_pinned = Vec::with_capacity(num_verts + num_edges);
        sub_pinned.extend_from_slice(pinned);

        for (eid, &(u, v)) in edge_endpoints.iter().enumerate() {
            all_nbrs[u as usize].push(v);
            all_nbrs[v as usize].push(u);
            let opps = &edge_opposites[eid];
            if opps.len() == 2 {
                odd_rules.push(OddRule::Interior(u, v, opps[0], opps[1]));
            } else {
                odd_rules.push(OddRule::Boundary(u, v));
                bnd_nbrs[u as usize].push(v);
                bnd_nbrs[v as usize].push(u);
            }
            sub_pinned.push(pinned[u as usize] && pinned[v as usize]);
        }

        let mut even_rules = Vec::with_capacity(num_verts);
        let mut even_nbrs = Vec::with_capacity(num_edges * 2);

        for v in 0..num_verts {
            if pinned[v] {
                even_rules.push(EvenRule::Fixed(v as u32));
                continue;
            }
            let bn = &bnd_nbrs[v];
            if bn.len() == 2 {
                even_rules.push(EvenRule::Boundary {
                    center: v as u32,
                    b0: bn[0],
                    b1: bn[1],
                });
                continue;
            }
            if !bn.is_empty() || all_nbrs[v].is_empty() {
                even_rules.push(EvenRule::Fixed(v as u32));
                continue;
            }

            let nbrs = &all_nbrs[v];
            let k = nbrs.len();
            let beta = if k == 3 {
                3.0 / 16.0
            } else {
                let c = 0.375 + 0.25 * (std::f32::consts::TAU / k as f32).cos();
                (0.625 - c * c) / k as f32
            };
            let start = even_nbrs.len() as u32;
            even_nbrs.extend_from_slice(nbrs);
            even_rules.push(EvenRule::Interior {
                center: v as u32,
                nbr_start: start,
                nbr_len: k as u16,
                beta,
            });
        }

        Self {
            even_rules,
            even_nbrs,
            odd_rules,
            sub_faces,
            sub_pinned,
        }
    }

    pub fn vertex_count(&self) -> usize {
        self.even_rules.len() + self.odd_rules.len()
    }

    pub fn index_count(&self) -> usize {
        self.sub_faces.len() * 3
    }

    pub fn evaluate(&self, coarse: &[Vec3], out_pos: &mut Vec<Vec3>) {
        out_pos.clear();
        out_pos.reserve(self.vertex_count());

        for &rule in &self.even_rules {
            let p = match rule {
                EvenRule::Fixed(i) => coarse[i as usize],
                EvenRule::Boundary { center, b0, b1 } => {
                    coarse[center as usize] * 0.75
                        + (coarse[b0 as usize] + coarse[b1 as usize]) * 0.125
                }
                EvenRule::Interior {
                    center,
                    nbr_start,
                    nbr_len,
                    beta,
                } => {
                    let s = nbr_start as usize;
                    let len = nbr_len as usize;
                    let mut sum = Vec3::ZERO;
                    for &ni in &self.even_nbrs[s..s + len] {
                        sum += coarse[ni as usize];
                    }
                    coarse[center as usize] * (1.0 - len as f32 * beta) + sum * beta
                }
            };
            out_pos.push(p);
        }

        for &rule in &self.odd_rules {
            let p = match rule {
                OddRule::Boundary(u, v) => (coarse[u as usize] + coarse[v as usize]) * 0.5,
                OddRule::Interior(u, v, o0, o1) => {
                    (coarse[u as usize] + coarse[v as usize]) * 0.375
                        + (coarse[o0 as usize] + coarse[o1 as usize]) * 0.125
                }
            };
            out_pos.push(p);
        }
    }

    pub fn recompute_normals(&self, positions: &[Vec3], out_normals: &mut Vec<Vec3>) {
        out_normals.resize(positions.len(), Vec3::ZERO);
        out_normals.fill(Vec3::ZERO);
        for &[i, j, k] in &self.sub_faces {
            let a = positions[i as usize];
            let b = positions[j as usize];
            let c = positions[k as usize];
            let n = (b - a).cross(c - a);
            out_normals[i as usize] += n;
            out_normals[j as usize] += n;
            out_normals[k as usize] += n;
        }
        for n in out_normals.iter_mut() {
            let len = n.length();
            *n = if len > 1e-8 { *n / len } else { Vec3::Y };
        }
    }
}
