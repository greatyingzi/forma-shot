//! Minimal GLB (glTF 2.0 binary) reader: positions + normals + indices.
//! glTF is Y-up; the renderer works Z-up, so vertices are converted on load.

use crate::math::V3;

pub struct Mesh {
    pub tris: Vec<[V3; 3]>,
    pub vnormals: Vec<[V3; 3]>,
    pub bmin: V3,
    pub bmax: V3,
}

impl Mesh {
    pub fn center(&self) -> V3 {
        V3::new(
            (self.bmin.x + self.bmax.x) * 0.5,
            (self.bmin.y + self.bmax.y) * 0.5,
            (self.bmin.z + self.bmax.z) * 0.5,
        )
    }
    pub fn radius(&self) -> f64 {
        let c = self.center();
        let d = self.bmax.sub(c);
        d.len().max(self.bmin.sub(c).len())
    }
    pub fn tri_count(&self) -> usize {
        self.tris.len()
    }
}

fn f32_at(bin: &[u8], off: usize) -> f64 {
    let b = [
        bin[off],
        bin[off + 1],
        bin[off + 2],
        bin[off + 3],
    ];
    f32::from_le_bytes(b) as f64
}

fn read_accessor(
    json: &serde_json::Value,
    bin: &[u8],
    idx: usize,
) -> Result<(Vec<f64>, usize), String> {
    let acc = json
        .get("accessors")
        .and_then(|a| a.get(idx))
        .ok_or_else(|| format!("missing accessor {}", idx))?;
    let count = acc.get("count").and_then(|c| c.as_u64()).unwrap_or(0) as usize;
    let comp_type = acc
        .get("componentType")
        .and_then(|c| c.as_u64())
        .unwrap_or(5126);
    let type_name = acc.get("type").and_then(|t| t.as_str()).unwrap_or("VEC3");
    let items = match type_name {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        _ => 3,
    };
    let view_idx = acc
        .get("bufferView")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("accessor {} has no bufferView", idx))?
        as usize;
    let view = json
        .get("bufferViews")
        .and_then(|v| v.get(view_idx))
        .ok_or_else(|| format!("missing bufferView {}", view_idx))?;
    let view_off = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let stride = view
        .get("byteStride")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let acc_off = acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let comp_size = match comp_type {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        _ => 4,
    };
    let stride = if stride == 0 {
        comp_size * items
    } else {
        stride
    };
    let mut out = Vec::with_capacity(count * items);
    for i in 0..count {
        let base = view_off + acc_off + i * stride;
        for c in 0..items {
            let p = base + c * comp_size;
            if p + comp_size > bin.len() {
                break;
            }
            let v = match comp_type {
                5126 => f32_at(bin, p),
                5125 => u32::from_le_bytes([bin[p], bin[p + 1], bin[p + 2], bin[p + 3]]) as f64,
                5123 => u16::from_le_bytes([bin[p], bin[p + 1]]) as f64,
                5121 => bin[p] as f64,
                _ => 0.0,
            };
            out.push(v);
        }
    }
    Ok((out, items))
}

pub fn load(path: &str) -> Result<Mesh, String> {
    let data = std::fs::read(path).map_err(|e| format!("read {}: {}", path, e))?;
    if data.len() < 20 || &data[0..4] != b"glTF" {
        return Err(format!("{}: not a GLB file", path));
    }
    let mut off = 12usize;
    let mut json_text: Option<String> = None;
    let mut bin: &[u8] = &[];
    while off + 8 <= data.len() {
        let len = u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]) as usize;
        let ty = u32::from_le_bytes([
            data[off + 4],
            data[off + 5],
            data[off + 6],
            data[off + 7],
        ]);
        let start = off + 8;
        let end = (start + len).min(data.len());
        if ty == 0x4E4F_534A {
            json_text = Some(String::from_utf8_lossy(&data[start..end]).to_string());
        } else if ty == 0x004E_4942 {
            bin = &data[start..end];
        }
        off = end;
    }
    let json_text = json_text.ok_or("GLB has no JSON chunk")?;
    let json: serde_json::Value =
        serde_json::from_str(&json_text).map_err(|e| format!("bad GLB json: {}", e))?;

    let mut tris = Vec::new();
    let mut vnormals = Vec::new();
    let mut bmin = V3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut bmax = V3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);

    let meshes = json
        .get("meshes")
        .and_then(|m| m.as_array())
        .ok_or("GLB has no meshes")?;
    for mesh in meshes {
        let prims = mesh
            .get("primitives")
            .and_then(|p| p.as_array())
            .ok_or("mesh has no primitives")?;
        for prim in prims {
            let attrs = prim.get("attributes").ok_or("primitive has no attributes")?;
            let pos_idx = attrs
                .get("POSITION")
                .and_then(|v| v.as_u64())
                .ok_or("primitive has no POSITION")? as usize;
            let (pos, _) = read_accessor(&json, bin, pos_idx)?;
            let nrm = match attrs.get("NORMAL").and_then(|v| v.as_u64()) {
                Some(i) => Some(read_accessor(&json, bin, i as usize)?.0),
                None => None,
            };
            let idx_data = match prim.get("indices").and_then(|v| v.as_u64()) {
                Some(i) => Some(read_accessor(&json, bin, i as usize)?.0),
                None => None,
            };
            let vcount = pos.len() / 3;
            let tri_count = match &idx_data {
                Some(idx) => idx.len() / 3,
                None => vcount / 3,
            };
            // glTF Y-up -> Z-up: (x, y, z) -> (x, -z, y)
            let conv = |i: usize| -> V3 {
                let x = pos[i * 3];
                let y = pos[i * 3 + 1];
                let z = pos[i * 3 + 2];
                V3::new(x, -z, y)
            };
            for t in 0..tri_count {
                let (i0, i1, i2) = match &idx_data {
                    Some(idx) => (
                        idx[t * 3] as usize,
                        idx[t * 3 + 1] as usize,
                        idx[t * 3 + 2] as usize,
                    ),
                    None => (t * 3, t * 3 + 1, t * 3 + 2),
                };
                if i0 >= vcount || i1 >= vcount || i2 >= vcount {
                    continue;
                }
                let (a, b, c) = (conv(i0), conv(i1), conv(i2));
                for v in [a, b, c] {
                    if v.x < bmin.x { bmin.x = v.x; }
                    if v.y < bmin.y { bmin.y = v.y; }
                    if v.z < bmin.z { bmin.z = v.z; }
                    if v.x > bmax.x { bmax.x = v.x; }
                    if v.y > bmax.y { bmax.y = v.y; }
                    if v.z > bmax.z { bmax.z = v.z; }
                }
                tris.push([a, b, c]);
                let normals = match &nrm {
                    Some(n) => [
                        V3::new(n[i0 * 3], -n[i0 * 3 + 2], n[i0 * 3 + 1]),
                        V3::new(n[i1 * 3], -n[i1 * 3 + 2], n[i1 * 3 + 1]),
                        V3::new(n[i2 * 3], -n[i2 * 3 + 2], n[i2 * 3 + 1]),
                    ],
                    None => [V3::new(0.0, 0.0, 0.0); 3],
                };
                vnormals.push(normals);
            }
        }
    }
    if tris.is_empty() {
        return Err("GLB produced no triangles".into());
    }
    Ok(Mesh { tris, vnormals, bmin, bmax })
}
