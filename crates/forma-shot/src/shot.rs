//! Shot description: camera path, one or more scene meshes with their own rigid
//! keyframes, and the output channel selection.

use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
pub struct CamKey {
    pub t: f64,
    pub pos: [f64; 3],
    pub target: [f64; 3],
    #[serde(default)]
    pub lens: Option<f64>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ActorKey {
    pub t: f64,
    /// Yaw about +Z, degrees.
    #[serde(default)]
    pub rot_z: Option<f64>,
    #[serde(default)]
    pub pos: Option<[f64; 3]>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct SceneEntry {
    pub file: String,
    /// Grey value multiplier for this object (0..1). Layering objects by albedo
    /// is what makes a single-colour greybox readable: 0.90 foreground,
    /// 0.78 mid, 0.66 background reads like depth even in flat shading.
    #[serde(default)]
    pub albedo: Option<f64>,
    #[serde(default)]
    pub keys: Vec<ActorKey>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Shot {
    /// Legacy single-scene form.
    #[serde(default)]
    pub scene: Option<String>,
    /// Multi-object form: each entry is its own mesh with its own keyframes.
    #[serde(default)]
    pub scenes: Vec<SceneEntry>,
    #[serde(default)]
    pub size: Option<[usize; 2]>,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub ssaa: Option<usize>,
    #[serde(default)]
    pub channels: Option<Vec<String>>,
    #[serde(default)]
    pub bg: Option<u8>,
    #[serde(default)]
    pub ao: Option<bool>,
    #[serde(default)]
    pub outline: Option<bool>,
    #[serde(default)]
    pub outline_strength: Option<f32>,
    #[serde(default)]
    pub camera: Vec<CamKey>,
    /// Legacy keyframes for the single scene.
    #[serde(default)]
    pub actors: Vec<ActorKey>,
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

fn keys_at(keys: &[ActorKey], t: f64) -> (f64, [f64; 3]) {
    if keys.is_empty() {
        return (0.0, [0.0, 0.0, 0.0]);
    }
    let first = &keys[0];
    let last = &keys[keys.len() - 1];
    if t <= first.t || keys.len() == 1 {
        return (first.rot_z.unwrap_or(0.0), first.pos.unwrap_or([0.0; 3]));
    }
    if t >= last.t {
        return (last.rot_z.unwrap_or(0.0), last.pos.unwrap_or([0.0; 3]));
    }
    for i in 0..keys.len() - 1 {
        let a = &keys[i];
        let b = &keys[i + 1];
        if t >= a.t && t <= b.t {
            let u = (t - a.t) / (b.t - a.t).max(1e-9);
            return (
                lerp(a.rot_z.unwrap_or(0.0), b.rot_z.unwrap_or(0.0), u),
                lerp3(a.pos.unwrap_or([0.0; 3]), b.pos.unwrap_or([0.0; 3]), u),
            );
        }
    }
    (last.rot_z.unwrap_or(0.0), last.pos.unwrap_or([0.0; 3]))
}

impl Shot {
    pub fn fps(&self) -> f64 {
        self.fps.unwrap_or(24.0)
    }
    pub fn duration(&self) -> f64 {
        self.duration.unwrap_or(4.0)
    }
    pub fn size(&self) -> (usize, usize) {
        let s = self.size.unwrap_or([1280, 720]);
        (s[0].max(16), s[1].max(16))
    }
    pub fn ssaa(&self) -> usize {
        self.ssaa.unwrap_or(2).clamp(1, 4)
    }
    pub fn wants(&self, channel: &str) -> bool {
        match &self.channels {
            Some(list) => list.iter().any(|c| c == channel),
            None => true,
        }
    }
    /// All meshes to draw, each with its own keyframe track.
    pub fn entries(&self) -> Vec<(String, Vec<ActorKey>, f64)> {
        if !self.scenes.is_empty() {
            self.scenes
                .iter()
                .map(|s| (s.file.clone(), s.keys.clone(), s.albedo.unwrap_or(1.0)))
                .collect()
        } else if let Some(s) = &self.scene {
            vec![(s.clone(), self.actors.clone(), 1.0)]
        } else {
            Vec::new()
        }
    }
    pub fn camera_at(&self, t: f64) -> (([f64; 3], [f64; 3]), f64) {
        if self.camera.is_empty() {
            return (([4.0, -5.0, 1.8], [0.0, 0.0, 0.9]), 50.0);
        }
        if self.camera.len() == 1 || t <= self.camera[0].t {
            let k = &self.camera[0];
            return ((k.pos, k.target), k.lens.unwrap_or(50.0));
        }
        let last = &self.camera[self.camera.len() - 1];
        if t >= last.t {
            return ((last.pos, last.target), last.lens.unwrap_or(50.0));
        }
        for i in 0..self.camera.len() - 1 {
            let a = &self.camera[i];
            let b = &self.camera[i + 1];
            if t >= a.t && t <= b.t {
                let u = (t - a.t) / (b.t - a.t).max(1e-9);
                let lens = lerp(a.lens.unwrap_or(50.0), b.lens.unwrap_or(50.0), u);
                return ((lerp3(a.pos, b.pos, u), lerp3(a.target, b.target, u)), lens);
            }
        }
        ((last.pos, last.target), last.lens.unwrap_or(50.0))
    }
    pub fn actor_at(&self, t: f64) -> (f64, [f64; 3]) {
        let (rot, pos) = keys_at(&self.actors, t);
        (rot.to_radians(), pos)
    }
    /// Frame-sequence file names: "father_%04d.glb" resolves per frame, which is
    /// how a procedurally re-posed mesh (real leg motion) is played back without
    /// a skinning system.
    pub fn is_sequence(file: &str) -> bool {
        file.contains("%04d")
    }
    pub fn seq_file(file: &str, frame: usize) -> String {
        file.replace("%04d", &format!("{:04}", frame))
    }
    /// Transform for one scene entry at time t (radians + world offset).
    pub fn entry_at(keys: &[ActorKey], t: f64) -> (f64, [f64; 3]) {
        let (rot, pos) = keys_at(keys, t);
        (rot.to_radians(), pos)
    }
}
