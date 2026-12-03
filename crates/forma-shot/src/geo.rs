//! In-process formа evaluation: source text -> triangles.
//!
//! Calling the forma binary once per frame costs ~365 ms in process startup and
//! re-parsing. Linking the crates directly makes the same geometry in a few ms,
//! which is what the 15 s end-to-end target needs.

use crate::glb::Mesh;
use crate::math::V3;
use forma_lang::{eval_script, Dialect};

pub fn eval_forma(src: &str) -> Result<Mesh, String> {
    let mut scene = forma_core::Scene::new();
    eval_script(&mut scene, Dialect::Pipe, src)?;
    // A z-buffered renderer does not need the union: overlapping primitives draw
    // correctly on their own, and boolean evaluation is what made per-frame
    // regeneration cost ~350 ms. Every part is concatenated instead.
    let names = scene.part_names();
    if names.is_empty() {
        return Err("forma source produced no part".to_string());
    }
    let mut tris: Vec<[V3; 3]> = Vec::new();
    let mut bmin = V3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut bmax = V3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for name in names {
        let pm = scene
            .get_part(&name)
            .map_err(|e| format!("part '{}': {:?}", name, e))?;
        for fi in 0..pm.faces.len() {
            let face = &pm.faces[fi];
            // triangulate_face_corners yields CORNER indices into face.verts,
            // not vertex indices — indexing verts with them shreds the mesh.
            for t in pm.triangulate_face_corners(fi) {
                let mut tri = [V3::new(0.0, 0.0, 0.0); 3];
                for k in 0..3 {
                    let v = pm.verts[face.verts[t[k]]];
                    let p = V3::new(v.x, v.y, v.z);
                    tri[k] = p;
                    bmin = V3::new(bmin.x.min(p.x), bmin.y.min(p.y), bmin.z.min(p.z));
                    bmax = V3::new(bmax.x.max(p.x), bmax.y.max(p.y), bmax.z.max(p.z));
                }
                tris.push(tri);
            }
        }
    }
    Ok(Mesh { tris, vnormals: Vec::new(), bmin, bmax })
}
