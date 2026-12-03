//! z-buffer rasterizer. One canvas accumulates any number of meshes, each with its
//! own rigid transform, and produces four conditioning channels in one pass:
//! clay RGB (hemispheric Lambert + facing-weighted SSAO + crease outlines),
//! normalized depth, view-space normals and a silhouette mask.

use crate::glb::Mesh;
use crate::math::{rigid_z, xf, M4, V3};

pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    pub depth: Vec<f32>,
    pub nrm: Vec<[f32; 3]>,
    pub mask: Vec<u8>,
}

pub struct Params {
    pub w: usize,
    pub h: usize,
    pub fovy: f64,
    pub z_near: f32,
    pub z_far: f32,
    pub light: V3,
    pub bg: u8,
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    rgb: Vec<u8>,
    zbuf: Vec<f32>,
    depth: Vec<f32>,
    nrm: Vec<[f32; 3]>,
    mask: Vec<u8>,
    z_near: f32,
    z_far: f32,
    tan_half: f64,
    aspect: f64,
    light: V3,
    pub cull: bool,
}

impl Canvas {
    pub fn new(p: &Params) -> Self {
        let n = p.w * p.h;
        let mut rgb = vec![0u8; n * 3];
        for i in 0..n {
            rgb[i * 3] = p.bg;
            rgb[i * 3 + 1] = p.bg.wrapping_add(1);
            rgb[i * 3 + 2] = p.bg.wrapping_add(3);
        }
        Canvas {
            w: p.w,
            h: p.h,
            rgb,
            zbuf: vec![f32::INFINITY; n],
            depth: vec![1.0; n],
            nrm: vec![[0.0, 0.0, 1.0]; n],
            mask: vec![0u8; n],
            z_near: p.z_near,
            z_far: p.z_far,
            tan_half: (p.fovy * 0.5).tan(),
            aspect: p.w as f64 / p.h as f64,
            light: p.light,
            cull: std::env::var("FS_CULL").map(|v| v != "0").unwrap_or(true),
        }
    }

    /// Draw one mesh with a rigid (yaw + translation) transform.
    pub fn draw(&mut self, mesh: &Mesh, view: &M4, angle_rad: f64, offset: V3, albedo: f64) {
        let (w, h) = (self.w, self.h);
        for tri in &mesh.tris {
            let mut cam = [[0.0f64; 3]; 3];
            for (k, v) in tri.iter().enumerate() {
                let t = rigid_z(*v, angle_rad, offset);
                let c = xf(view, t);
                cam[k] = [c[0], c[1], c[2]];
            }
            let pieces = clip_near(&cam, 0.05);
            if pieces.is_empty() {
                continue;
            }
            let e1 = tri[1].sub(tri[0]);
            let e2 = tri[2].sub(tri[0]);
            let mut nw = e1.cross(e2).norm();
            let centroid = tri[0].add(tri[1]).add(tri[2]).mul(1.0 / 3.0);
            let cam_pos = world_cam_pos(view);
            let facing = nw.dot(cam_pos.sub(centroid));
            if facing < 0.0 {
                if self.cull {
                    continue; // back-face culling: interior faces of boolean unions
                              // otherwise fight with real surfaces and stripe the frame
                }
                nw = nw.mul(-1.0);
            }
            let key = nw.dot(self.light).max(0.0);
            let hemi = (nw.z * 0.5 + 0.5).clamp(0.0, 1.0);
            let shade = ((0.62 + 0.26 * key + 0.12 * hemi) * albedo).min(1.0);
            let nv = view_normal(view, nw);

            for piece in &pieces {
                let mut sc = [(0.0f64, 0.0f64, 0.0f64); 3];
                let mut ok = true;
                for k in 0..3 {
                    let dc = -piece[k][2];
                    if dc <= 1e-6 {
                        ok = false;
                        break;
                    }
                    let ndc_x = (piece[k][0] * (1.0 / self.tan_half) / self.aspect) / dc;
                    let ndc_y = (piece[k][1] * (1.0 / self.tan_half)) / dc;
                    sc[k] = (
                        (ndc_x * 0.5 + 0.5) * w as f64,
                        (1.0 - (ndc_y * 0.5 + 0.5)) * h as f64,
                        dc,
                    );
                }
                if !ok {
                    continue;
                }
                let area = (sc[1].0 - sc[0].0) * (sc[2].1 - sc[0].1)
                    - (sc[2].0 - sc[0].0) * (sc[1].1 - sc[0].1);
                if area.abs() < 1e-9 {
                    continue;
                }
                let minx = sc[0].0.min(sc[1].0).min(sc[2].0).floor().max(0.0) as usize;
                let maxx = sc[0].0.max(sc[1].0).max(sc[2].0).ceil().min((w - 1) as f64) as usize;
                let miny = sc[0].1.min(sc[1].1).min(sc[2].1).floor().max(0.0) as usize;
                let maxy = sc[0].1.max(sc[1].1).max(sc[2].1).ceil().min((h - 1) as f64) as usize;
                if minx > maxx || miny > maxy {
                    continue;
                }
                let inv_area = 1.0 / area;
                for y in miny..=maxy {
                    let py = y as f64 + 0.5;
                    let row = y * w;
                    for x in minx..=maxx {
                        let px = x as f64 + 0.5;
                        let w0 = ((sc[1].0 - sc[0].0) * (py - sc[0].1)
                            - (px - sc[0].0) * (sc[1].1 - sc[0].1))
                            * inv_area;
                        let w1 = ((px - sc[0].0) * (sc[2].1 - sc[0].1)
                            - (sc[2].0 - sc[0].0) * (py - sc[0].1))
                            * inv_area;
                        let w2 = 1.0 - w0 - w1;
                        // A strict inside test drops pixels that sit exactly on the shared
                        // edge of two triangles, which shows up as notches along every box
                        // corner. Allow a tiny tolerance and let the depth test decide.
                        const EDGE_EPS: f64 = 1e-6;
                        if w0 < -EDGE_EPS || w1 < -EDGE_EPS || w2 < -EDGE_EPS {
                            continue;
                        }
                        // Depth must be interpolated perspective-correctly: linear
                        // interpolation of view-space z across a long triangle is what
                        // produced the striped, self-intersecting platforms.
                        let iw = w0 / sc[0].2 + w1 / sc[1].2 + w2 / sc[2].2;
                        if iw <= 0.0 {
                            continue;
                        }
                        let d = (1.0 / iw) as f32;
                        let o = row + x;
                        // small relative bias keeps coplanar surfaces (rails on sleepers,
                        // platform lips) from fighting each other
                        if d < self.zbuf[o] * (1.0 - 2e-5) {
                            self.zbuf[o] = d;
                            let v = (shade * 255.0) as u8;
                            self.rgb[o * 3] = v;
                            self.rgb[o * 3 + 1] = v;
                            self.rgb[o * 3 + 2] = v;
                            let norm = ((d - self.z_near) / (self.z_far - self.z_near)).clamp(0.0, 1.0);
                            self.depth[o] = norm;
                            self.nrm[o] = [nv.x as f32, nv.y as f32, nv.z as f32];
                            self.mask[o] = 255;
                        }
                    }
                }
            }
        }
    }

    pub fn finish(self) -> Frame {
        Frame {
            w: self.w,
            h: self.h,
            rgb: self.rgb,
            depth: self.depth,
            nrm: self.nrm,
            mask: self.mask,
        }
    }
}

fn world_cam_pos(view: &M4) -> V3 {
    let r = [
        [view[0][0], view[1][0], view[2][0]],
        [view[0][1], view[1][1], view[2][1]],
        [view[0][2], view[1][2], view[2][2]],
    ];
    let t = [view[0][3], view[1][3], view[2][3]];
    V3::new(
        -(r[0][0] * t[0] + r[0][1] * t[1] + r[0][2] * t[2]),
        -(r[1][0] * t[0] + r[1][1] * t[1] + r[1][2] * t[2]),
        -(r[2][0] * t[0] + r[2][1] * t[1] + r[2][2] * t[2]),
    )
}

fn view_normal(view: &M4, n: V3) -> V3 {
    V3::new(
        view[0][0] * n.x + view[0][1] * n.y + view[0][2] * n.z,
        view[1][0] * n.x + view[1][1] * n.y + view[1][2] * n.z,
        view[2][0] * n.x + view[2][1] * n.y + view[2][2] * n.z,
    )
    .norm()
}

/// Sutherland-Hodgman clip against the near plane. Required for interior shots:
/// walls and floors always straddle the camera.
fn clip_near(tri: &[[f64; 3]; 3], near: f64) -> Vec<[[f64; 3]; 3]> {
    let inside = |p: &[f64; 3]| -p[2] >= near;
    let mut poly: Vec<[f64; 3]> = Vec::with_capacity(4);
    for i in 0..3 {
        let a = tri[i];
        let b = tri[(i + 1) % 3];
        let ain = inside(&a);
        let bin = inside(&b);
        if ain {
            poly.push(a);
        }
        if ain != bin {
            let denom = b[2] - a[2];
            if denom.abs() > 1e-12 {
                let t = (-near - a[2]) / denom;
                poly.push([
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ]);
            }
        }
    }
    let mut out = Vec::new();
    if poly.len() >= 3 {
        for i in 1..poly.len() - 1 {
            out.push([poly[0], poly[i], poly[i + 1]]);
        }
    }
    out
}

pub fn downsample(src: &Frame, factor: usize) -> Frame {
    if factor <= 1 {
        return Frame { w: src.w, h: src.h, rgb: src.rgb.clone(), depth: src.depth.clone(), nrm: src.nrm.clone(), mask: src.mask.clone() };
    }
    let (w, h) = (src.w / factor, src.h / factor);
    let mut rgb = vec![0u8; w * h * 3];
    let mut depth = vec![1.0f32; w * h];
    let mut nrm = vec![[0.0f32, 0.0f32, 1.0f32]; w * h];
    let mut mask = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 3];
            let mut best = f32::INFINITY;
            let mut nacc = [0.0f32; 3];
            let mut cnt = 0.0f32;
            let mut covered = 0u32;
            for dy in 0..factor {
                for dx in 0..factor {
                    let sx = x * factor + dx;
                    let sy = y * factor + dy;
                    let so = sy * src.w + sx;
                    for c in 0..3 {
                        acc[c] += src.rgb[so * 3 + c] as u32;
                    }
                    if src.mask[so] > 0 {
                        covered += 1;
                        if src.depth[so] < best {
                            best = src.depth[so];
                        }
                        nacc[0] += src.nrm[so][0];
                        nacc[1] += src.nrm[so][1];
                        nacc[2] += src.nrm[so][2];
                        cnt += 1.0;
                    }
                }
            }
            let o = y * w + x;
            let div = (factor * factor) as u32;
            for c in 0..3 {
                rgb[o * 3 + c] = (acc[c] / div) as u8;
            }
            if covered > 0 {
                depth[o] = best;
                mask[o] = 255;
                nrm[o] = [nacc[0] / cnt, nacc[1] / cnt, nacc[2] / cnt];
            }
        }
    }
    Frame { w, h, rgb, depth, nrm, mask }
}

pub fn ssao(frame: &mut Frame, z_near: f32, z_far: f32, fovy: f64, radius_world: f32, strength: f32, bias: f32) {
    let (w, h) = (frame.w, frame.h);
    let pattern: [(f32, f32); 8] = [
        (0.70, 0.70), (-0.70, 0.70), (0.70, -0.70), (-0.70, -0.70),
        (1.25, 0.0), (-1.25, 0.0), (0.0, 1.25), (0.0, -1.25),
    ];
    let src = frame.depth.clone();
    let mask = frame.mask.clone();
    let nrm = frame.nrm.clone();
    let tan_half = (fovy * 0.5).tan() as f32;
    let px_per_world_at_1m = h as f32 * 0.5 / tan_half;
    let mut occ = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let o = y * w + x;
            if mask[o] == 0 {
                continue;
            }
            let dc = z_near + src[o] * (z_far - z_near);
            if dc <= 1e-3 {
                continue;
            }
            let r_px = (radius_world * px_per_world_at_1m / dc).clamp(1.5, 48.0);
            let mut count = 0.0f32;
            for (px, py) in pattern.iter() {
                let nx = x as f32 + px * r_px * 0.5;
                let ny = y as f32 + py * r_px * 0.5;
                if nx < 0.0 || ny < 0.0 || nx >= w as f32 || ny >= h as f32 {
                    continue;
                }
                let no = ny as usize * w + nx as usize;
                if mask[no] == 0 {
                    continue;
                }
                let dn = z_near + src[no] * (z_far - z_near);
                if dn < dc - bias && dc - dn < radius_world {
                    count += 1.0;
                }
            }
            let facing = (-nrm[o][2]).clamp(0.0, 1.0);
            occ[o] = (count / 8.0) * facing.powf(0.7);
        }
    }
    for o in 0..w * h {
        if mask[o] == 0 || occ[o] <= 0.0 {
            continue;
        }
        let f = 1.0 - strength * occ[o];
        for c in 0..3 {
            frame.rgb[o * 3 + c] = (frame.rgb[o * 3 + c] as f32 * f) as u8;
        }
    }
}

pub fn outline(frame: &mut Frame, z_near: f32, z_far: f32, rel_depth_eps: f32, normal_cos: f32, strength: f32) {
    let (w, h) = (frame.w, frame.h);
    let src_depth = frame.depth.clone();
    let src_nrm = frame.nrm.clone();
    let src_mask = frame.mask.clone();
    for y in 0..h {
        for x in 0..w {
            let o = y * w + x;
            if src_mask[o] == 0 {
                continue;
            }
            // frame.depth is normalised inside [near, far]; comparing normalised values
            // relatively makes tiny grazing-plane deltas look huge. Work in metres.
            let m = |dn: f32| z_near + dn.clamp(0.0, 1.0) * (z_far - z_near);
            let d0 = m(src_depth[o]).max(1e-3);
            let n0 = src_nrm[o];
            let mut edge = false;
            for (dx, dy) in [(1i32, 0i32), (0, 1), (1, 1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let no = ny as usize * w + nx as usize;
                if src_mask[no] == 0 {
                    edge = true; // silhouette against the background
                    break;
                }
                // Depth test must be *relative* to the pixel's own distance: a fixed
                // threshold on normalised depth fires on every grazing plane and paints
                // the whole surface with stripes.
                // Depth-jump detection is intentionally limited to real silhouette
                // gaps: on shared triangle edges the interpolated depths of the two
                // halves disagree by enough to paint the whole face with diagonals.
                // Creases come from the normal test below; the mask above handles
                // object boundaries.
                if rel_depth_eps < 90.0 {
                    let d1 = m(src_depth[no]).max(1e-3);
                    if ((d1 - d0).abs() / d0.min(d1) > rel_depth_eps) {
                        edge = true;
                        break;
                    }
                }
                // Only a real crease draws a line: coplanar triangles of one quad have
                // the same normal and must stay clean.
                let n1 = src_nrm[no];
                if n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2] < normal_cos {
                    edge = true;
                    break;
                }
            }
            if edge {
                for c in 0..3 {
                    let v = frame.rgb[o * 3 + c] as f32 * (1.0 - strength);
                    frame.rgb[o * 3 + c] = v as u8;
                }
            }
        }
    }
}

pub fn write_ppm(path: &str, rgb: &[u8], w: usize, h: usize) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    write!(f, "P6\n{} {}\n255\n", w, h)?;
    f.write_all(rgb)
}

pub fn write_depth_pgm(path: &str, depth: &[f32], w: usize, h: usize) -> std::io::Result<()> {
    use std::io::Write;
    let mut buf = Vec::with_capacity(w * h * 2);
    for d in depth {
        let v = ((1.0 - d.clamp(0.0, 1.0)) * 65535.0) as u16;
        buf.extend_from_slice(&v.to_be_bytes());
    }
    let mut f = std::fs::File::create(path)?;
    write!(f, "P5\n{} {}\n65535\n", w, h)?;
    f.write_all(&buf)
}

pub fn write_mask_pgm(path: &str, mask: &[u8], w: usize, h: usize) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    write!(f, "P5\n{} {}\n255\n", w, h)?;
    f.write_all(mask)
}
