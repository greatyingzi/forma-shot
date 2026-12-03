//! forma-shot — white-model (greybox) shot renderer.
//!
//!   forma-shot info  <mesh.glb>
//!   forma-shot build <shot.json> --out <dir> [--encode] [--clean] [--ssaa N] [--size WxH]

mod geo;
mod glb;
mod math;
mod object;
mod raster;
mod shot;

use math::{lens_to_fovy, look_at, V3};
use raster::{downsample, outline, ssao, write_depth_pgm, write_mask_pgm, write_ppm, Canvas, Params};
use shot::Shot;
use std::path::Path;
use std::process::Command;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("forma-shot — white-model shot renderer (fork of forma v0.4.1, MIT)");
        eprintln!();
        eprintln!("usage:");
        eprintln!("  forma-shot info  <mesh.glb>");
        eprintln!("  forma-shot build <shot.json> --out <dir> [--encode] [--clean] [--ssaa N] [--size WxH]");
        std::process::exit(2);
    }
    let res = match args[0].as_str() {
        "info" => cmd_info(&args[1..]),
        "setmeta" => cmd_setmeta(&args[1..]),
        "ground" => cmd_ground(&args[1..]),
        "object" => cmd_object(&args[1..]),
        "build" => cmd_build(&args[1..]),
        other => Err(format!("unknown command '{}'", other)),
    };
    if let Err(e) = res {
        eprintln!("error: {}", e);
        std::process::exit(1);
    }
}

fn cmd_info(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("info: missing <mesh.glb>")?;
    let mesh = glb::load(path)?;
    println!("file     : {}", path);
    println!("triangles: {}", mesh.tri_count());
    println!("bbox min : {:.3} {:.3} {:.3}", mesh.bmin.x, mesh.bmin.y, mesh.bmin.z);
    println!("bbox max : {:.3} {:.3} {:.3}", mesh.bmax.x, mesh.bmax.y, mesh.bmax.z);
    let c = mesh.center();
    println!("center   : {:.3} {:.3} {:.3}  radius {:.3}", c.x, c.y, c.z, mesh.radius());
    Ok(())
}

/// Emit scene metadata for a set GLB: bbox, detected floor level, up axis, units.
/// Generality starts here — every downstream stage (grounding actors, framing the
/// camera, validating paths) reads this instead of assuming a specific scene.
fn cmd_setmeta(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("setmeta: missing <set.glb>")?;
    let out = args.get(1).cloned();
    let mesh = glb::load(path)?;
    // floor detection: bucket triangles by z, take the bucket with the most area
    let mut area_by_bucket: std::collections::BTreeMap<i64, f64> = std::collections::BTreeMap::new();
    for tri in &mesh.tris {
        let n = tri[1].sub(tri[0]).cross(tri[2].sub(tri[0]));
        let area = n.len() * 0.5;
        if area <= 0.0 {
            continue;
        }
        // only near-horizontal faces vote for a floor
        if n.norm().z.abs() < 0.85 {
            continue;
        }
        let zc = (tri[0].z + tri[1].z + tri[2].z) / 3.0;
        let bucket = (zc * 20.0).round() as i64;
        *area_by_bucket.entry(bucket).or_insert(0.0) += area;
    }
    let floor_z = area_by_bucket
        .iter()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(b, _)| *b as f64 / 20.0)
        .unwrap_or(mesh.bmin.z);
    let meta = serde_json::json!({
        "file": path,
        "units": "meters",
        "up": "+Z",
        "floor_z": (floor_z * 1000.0).round() / 1000.0,
        "bbox": {
            "min": [mesh.bmin.x, mesh.bmin.y, mesh.bmin.z],
            "max": [mesh.bmax.x, mesh.bmax.y, mesh.bmax.z]
        },
        "size": [
            (mesh.bmax.x - mesh.bmin.x), (mesh.bmax.y - mesh.bmin.y), (mesh.bmax.z - mesh.bmin.z)
        ],
        "triangles": mesh.tri_count(),
        "walkable": {
            "note": "area above floor_z, inside bbox, excluding props; refined per scene",
            "min": [mesh.bmin.x, mesh.bmin.y],
            "max": [mesh.bmax.x, mesh.bmax.y]
        }
    });
    let text = serde_json::to_string_pretty(&meta).unwrap();
    match out {
        Some(p) => {
            std::fs::write(&p, text + "
").map_err(|e| format!("write {}: {}", p, e))?;
            println!("wrote {}", p);
        }
        None => println!("{}", text),
    }
    Ok(())
}

/// Surface height under (x, y): cast a ray straight down through the set.
/// Scene-agnostic grounding — a single floor_z is wrong on multi-level sets
/// (station platform vs track bed), which is exactly the generality trap.
fn cmd_ground(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("ground: missing <set.glb>")?;
    let x: f64 = args.get(1).ok_or("ground: missing x")?.parse().map_err(|_| "bad x")?;
    let y: f64 = args.get(2).ok_or("ground: missing y")?.parse().map_err(|_| "bad y")?;
    // only surfaces at or below the spawn height count as "the ground a person
    // standing here would stand on" (canopy roofs and umbrellas must not win)
    let from_z: f64 = match args.get(3) {
        Some(v) => v.parse().map_err(|_| "bad from_z")?,
        None => 2.0,
    };
    let mesh = glb::load(path)?;
    let mut best: Option<f64> = None;
    for tri in &mesh.tris {
        let (ax, ay) = (tri[0].x, tri[0].y);
        let (bx, by) = (tri[1].x, tri[1].y);
        let (cx, cy) = (tri[2].x, tri[2].y);
        let d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
        if d.abs() < 1e-12 {
            continue;
        }
        let u = ((by - cy) * (x - cx) + (cx - bx) * (y - cy)) / d;
        let v = ((cy - ay) * (x - cx) + (ax - cx) * (y - cy)) / d;
        let w = 1.0 - u - v;
        if u < 0.0 || v < 0.0 || w < 0.0 {
            continue;
        }
        let z = u * tri[0].z + v * tri[1].z + w * tri[2].z;
        if z > from_z {
            continue;
        }
        if best.map(|b| z > b).unwrap_or(true) {
            best = Some(z);
        }
    }
    match best {
        Some(z) => println!("{:.3}", z),
        None => return Err(format!("no surface under ({:.2}, {:.2})", x, y)),
    }
    Ok(())
}

/// Expand a declarative object description (JSON) into geometry.
///   forma-shot object desc.json [--out part.glb] [--emit]
/// The description is the asset: users add their own JSON, no model files.
fn cmd_object(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("object: missing <desc.json>")?;
    let mut out: Option<String> = None;
    let mut emit = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = Some(args.get(i).ok_or("--out needs a path")?.clone());
            }
            "--emit" => emit = true,
            other => return Err(format!("unexpected argument '{}'", other)),
        }
        i += 1;
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {}: {}", path, e))?;
    let desc: object::ObjectDesc =
        serde_json::from_str(&text).map_err(|e| format!("parse {}: {}", path, e))?;
    let forma = object::to_forma(&desc)?;
    if emit {
        println!("{}", forma);
        return Ok(());
    }
    let tmp = std::env::temp_dir().join(format!("{}.forma", desc.id));
    std::fs::write(&tmp, &forma).map_err(|e| format!("write temp: {}", e))?;
    let glb = out.unwrap_or_else(|| format!("{}.glb", desc.id));
    let bin = std::env::var("FORMA_BIN").unwrap_or_else(|_| "forma".to_string());
    let status = Command::new(&bin)
        .arg("eval")
        .arg("--no-strict")
        .arg("--out")
        .arg(&glb)
        .arg(&tmp)
        .status()
        .map_err(|e| format!("cannot run '{}': {} (set FORMA_BIN)", bin, e))?;
    if !status.success() {
        return Err(format!("forma eval failed for {}", desc.id));
    }
    println!("{} -> {} ({} elements)", desc.id, glb, desc.elements.len());
    Ok(())
}

/// Load a scene entry: .forma sources are evaluated in-process, everything else
/// goes through the GLB reader.
fn load_any(p: &std::path::Path) -> Result<glb::Mesh, String> {
    if p.extension().map(|e| e == "forma").unwrap_or(false) {
        let src = std::fs::read_to_string(p).map_err(|e| format!("read {}: {}", p.display(), e))?;
        return geo::eval_forma(&src).map_err(|e| format!("{}: {}", p.display(), e));
    }
    glb::load(&p.to_string_lossy())
}

fn cmd_build(args: &[String]) -> Result<(), String> {
    let mut shot_path: Option<String> = None;
    let mut out_dir: Option<String> = None;
    let mut encode = false;
    let mut clean = false;
    let mut ssaa_override: Option<usize> = None;
    let mut size_override: Option<(usize, usize)> = None;
    let mut still: Option<f64> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_dir = Some(args.get(i).ok_or("--out needs a directory")?.clone());
            }
            "--still" => {
                i += 1;
                still = Some(args.get(i).ok_or("--still needs a time in seconds")?.parse().map_err(|_| "--still must be a number")?);
            }
            "--encode" => encode = true,
            "--clean" => {
                encode = true;
                clean = true;
            }
            "--ssaa" => {
                i += 1;
                ssaa_override = Some(
                    args.get(i).ok_or("--ssaa needs a number")?.parse().map_err(|_| "--ssaa must be a number")?,
                );
            }
            "--size" => {
                i += 1;
                let s = args.get(i).ok_or("--size needs WxH")?;
                let p: Vec<&str> = s.split('x').collect();
                if p.len() != 2 {
                    return Err("--size must look like 1280x720".into());
                }
                size_override = Some((p[0].parse().map_err(|_| "bad width")?, p[1].parse().map_err(|_| "bad height")?));
            }
            other => {
                if shot_path.is_none() {
                    shot_path = Some(other.to_string());
                } else {
                    return Err(format!("unexpected argument '{}'", other));
                }
            }
        }
        i += 1;
    }

    let shot_path = shot_path.ok_or("build: missing <shot.json>")?;
    let out_dir = out_dir.unwrap_or_else(|| "frames".to_string());
    let text = std::fs::read_to_string(&shot_path).map_err(|e| format!("read {}: {}", shot_path, e))?;
    let mut shot: Shot = serde_json::from_str(&text).map_err(|e| format!("parse shot: {}", e))?;
    if let Some((w, h)) = size_override {
        shot.size = Some([w, h]);
    }
    if let Some(s) = ssaa_override {
        shot.ssaa = Some(s);
    }

    let base = Path::new(&shot_path).parent().unwrap_or(Path::new(".")).to_path_buf();
    let entries = shot.entries();
    if entries.is_empty() {
        return Err("shot has no scene(s)".into());
    }
    let mut meshes = Vec::new();
    for (file, keys, _albedo) in &entries {
        let resolve = |f: &str| -> std::path::PathBuf {
            if Path::new(f).is_absolute() { Path::new(f).to_path_buf() } else { base.join(f) }
        };
        if Shot::is_sequence(file) {
            // loaded per frame; keep a placeholder mesh to size the bbox
            let first = resolve(&Shot::seq_file(file, 0));
            let mesh = load_any(&first)?;
            meshes.push((mesh, keys.clone()));
        } else {
            let mesh = load_any(&resolve(file))?;
            meshes.push((mesh, keys.clone()));
        }
    }
    let mut seq_meshes: Vec<Option<glb::Mesh>> = meshes.iter().map(|_| None).collect();
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {}", out_dir, e))?;

    let (w, h) = shot.size();
    let fps = shot.fps();
    let (n_frames, t_offset) = match still {
        Some(t) => (1usize, t),
        None => (((shot.duration() * fps).round() as usize).max(1), 0.0),
    };
    let ssaa = shot.ssaa();
    let bg = shot.bg.unwrap_or(236);

    let mut bmin = V3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut bmax = V3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (mesh, keys) in &meshes {
        let pad = keys
            .iter()
            .map(|k| k.pos.unwrap_or([0.0; 3]).iter().fold(0.0f64, |a, v| a.max(v.abs())))
            .fold(0.0f64, f64::max);
        bmin = V3::new(bmin.x.min(mesh.bmin.x - pad), bmin.y.min(mesh.bmin.y - pad), bmin.z.min(mesh.bmin.z - pad));
        bmax = V3::new(bmax.x.max(mesh.bmax.x + pad), bmax.y.max(mesh.bmax.y + pad), bmax.z.max(mesh.bmax.z + pad));
    }
    let center = V3::new((bmin.x + bmax.x) * 0.5, (bmin.y + bmax.y) * 0.5, (bmin.z + bmax.z) * 0.5);
    let radius = bmax.sub(center).len().max(1e-3);
    let mut dmin = f64::INFINITY;
    let mut dmax = 0.0f64;
    for f in 0..=n_frames {
        let t = f as f64 / fps;
        let ((pos, _tgt), _lens) = shot.camera_at(t);
        let d = V3::from_slice(&pos).sub(center).len();
        dmin = dmin.min(d);
        dmax = dmax.max(d);
    }
    let z_near = (dmin - radius * 1.05).max(0.05) as f32;
    let z_far = (dmax + radius * 1.05).max(z_near as f64 + 0.1) as f32;
    let light = V3::new(-0.45, -0.55, 0.70).norm();
    let tris: usize = meshes.iter().map(|(m, _)| m.tri_count()).sum();

    println!(
        "forma-shot: {} meshes / {} tris | {} frames @ {:.0} fps | {}x{} (ssaa {}) | depth {:.2}..{:.2}",
        meshes.len(), tris, n_frames, fps, w, h, ssaa, z_near, z_far
    );


    let render_frame = |f: usize| -> Result<(), String> {
        let t = if still.is_some() { t_offset } else { f as f64 / fps };
        let ((pos, target), lens) = shot.camera_at(t);
        let eye = V3::from_slice(&pos);
        let tgt = V3::from_slice(&target);
        let view = look_at(eye, tgt, V3::new(0.0, 0.0, 1.0));
        let fovy = lens_to_fovy(lens, w as f64 / h as f64);
        let params = Params { w: w * ssaa, h: h * ssaa, fovy, z_near, z_far, light, bg };
        if std::env::var("FS_DUMP_CAM").is_ok() && f == 0 {
            eprintln!("CAM eye=({:.2},{:.2},{:.2}) target=({:.2},{:.2},{:.2}) lens={:.1} fovy={:.3}deg aspect={:.3}",
                eye.x, eye.y, eye.z, tgt.x, tgt.y, tgt.z, lens, fovy.to_degrees(), w as f64 / h as f64);
        }
        let mut canvas = Canvas::new(&params);
        for (idx, (mesh, keys)) in meshes.iter().enumerate() {
            let (angle, offset) = Shot::entry_at(keys, t);
            let albedo = entries[idx].2;
            let mut local: Option<glb::Mesh> = None;
            let draw_mesh: &glb::Mesh = if Shot::is_sequence(&entries[idx].0) {
                let fname = Shot::seq_file(&entries[idx].0, f);
                let p = if Path::new(&fname).is_absolute() { Path::new(&fname).to_path_buf() } else { base.join(&fname) };
                local = Some(load_any(&p)?);
                local.as_ref().unwrap()
            } else {
                mesh
            };
            canvas.draw(draw_mesh, &view, angle, V3::new(offset[0], offset[1], offset[2]), albedo);
        }
        let mut frame = downsample(&canvas.finish(), ssaa);
        if shot.ao.unwrap_or(true) {
            ssao(&mut frame, z_near, z_far, fovy, 0.12, 0.55, 0.02);
        }
        if shot.outline.unwrap_or(true) {
            let rel = std::env::var("FS_OUTLINE_REL").ok().and_then(|v| v.parse().ok()).unwrap_or(120.0);
            let cos = std::env::var("FS_OUTLINE_COS").ok().and_then(|v| v.parse().ok()).unwrap_or(0.94);
            outline(&mut frame, z_near, z_far, rel, cos, shot.outline_strength.unwrap_or(0.42));
        }
        let stem = format!("{}/f{:04}", out_dir, f);
        if shot.wants("rgb") {
            write_ppm(&format!("{}_rgb.ppm", stem), &frame.rgb, frame.w, frame.h).map_err(|e| e.to_string())?;
        }
        if shot.wants("depth") {
            write_depth_pgm(&format!("{}_depth.pgm", stem), &frame.depth, frame.w, frame.h).map_err(|e| e.to_string())?;
        }
        if shot.wants("normal") {
            let mut nbuf = Vec::with_capacity(frame.w * frame.h * 3);
            for n in &frame.nrm {
                nbuf.push(((n[0] * 0.5 + 0.5) * 255.0) as u8);
                nbuf.push(((n[1] * 0.5 + 0.5) * 255.0) as u8);
                nbuf.push(((n[2] * 0.5 + 0.5) * 255.0) as u8);
            }
            write_ppm(&format!("{}_normal.ppm", stem), &nbuf, frame.w, frame.h).map_err(|e| e.to_string())?;
        }
        if shot.wants("mask") {
            write_mask_pgm(&format!("{}_mask.pgm", stem), &frame.mask, frame.w, frame.h).map_err(|e| e.to_string())?;
        }
        Ok(())
    };

    // Frames are independent, so this is the cheap parallel axis: no shared z-buffer,
    // one canvas per worker. FS_THREADS=1 forces single-threaded for benchmarking.
    // Frames are independent: no shared z-buffer, one canvas per worker. std::thread
    // keeps this dependency-free (the crate registry was unreachable when this landed).
    let threads: usize = std::env::var("FS_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let errors = std::sync::Mutex::new(Vec::<String>::new());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| loop {
                let f = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if f >= n_frames {
                    break;
                }
                if let Err(e) = render_frame(f) {
                    errors.lock().unwrap().push(e);
                    break;
                }
            });
        }
    });
    if let Some(e) = errors.lock().unwrap().first() {
        return Err(e.clone());
    }

    println!("wrote {} frames to {}", n_frames, out_dir);
    if encode {
        encode_channels(&out_dir, fps, &shot);
        if clean {
            let mut removed = 0usize;
            if let Ok(rd) = std::fs::read_dir(&out_dir) {
                for entry in rd.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with('f') && (name.ends_with(".ppm") || name.ends_with(".pgm")) {
                        if std::fs::remove_file(entry.path()).is_ok() {
                            removed += 1;
                        }
                    }
                }
            }
            println!("  cleaned {} intermediate frame files", removed);
        }
    } else {
        println!(
            "encode: ffmpeg -framerate {:.0} -i {}/f%04d_rgb.ppm -c:v libx264 -pix_fmt yuv420p out.mp4",
            fps, out_dir
        );
    }
    Ok(())
}

fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string())
}

fn run(cmd: &mut Command) -> Result<(), String> {
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("ffmpeg exited with {:?}", s.code())),
        Err(e) => Err(format!("cannot run ffmpeg: {} (set FFMPEG=/path/to/ffmpeg)", e)),
    }
}

fn encode_channels(out_dir: &str, fps: f64, shot: &Shot) {
    let ff = ffmpeg_bin();
    let jobs: [(&str, &str, &str, bool); 4] = [
        ("rgb", "%04d_rgb.ppm", "clay.mp4", false),
        ("depth", "%04d_depth.pgm", "depth.mp4", true),
        ("normal", "%04d_normal.ppm", "normal.mp4", false),
        ("mask", "%04d_mask.pgm", "mask.mp4", true),
    ];
    for (channel, pattern, out, gray) in jobs {
        if !shot.wants(channel) {
            continue;
        }
        let mut cmd = Command::new(&ff);
        cmd.arg("-y")
            .arg("-loglevel")
            .arg("error")
            .arg("-framerate")
            .arg(format!("{:.3}", fps))
            .arg("-i")
            .arg(format!("{}/f{}", out_dir, pattern));
        if gray {
            cmd.arg("-vf").arg("format=gray");
        }
        cmd.arg("-c:v").arg("libx264").arg("-pix_fmt").arg("yuv420p").arg("-crf").arg("18")
            .arg(format!("{}/{}", out_dir, out));
        match run(&mut cmd) {
            Ok(()) => println!("  encoded {}", out),
            Err(e) => eprintln!("  encode {} failed: {}", out, e),
        }
    }
}
