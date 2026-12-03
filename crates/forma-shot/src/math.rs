//! Minimal vector / matrix math for the shot renderer.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl V3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        V3 { x, y, z }
    }
    pub fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn mul(self, s: f64) -> V3 {
        V3::new(self.x * s, self.y * s, self.z * s)
    }
    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        V3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-12 {
            V3::new(0.0, 0.0, 0.0)
        } else {
            self.mul(1.0 / l)
        }
    }
    pub fn lerp(self, o: V3, t: f64) -> V3 {
        V3::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }
    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
    pub fn from_slice(v: &[f64]) -> V3 {
        V3::new(
            *v.first().unwrap_or(&0.0),
            *v.get(1).unwrap_or(&0.0),
            *v.get(2).unwrap_or(&0.0),
        )
    }
}

pub type M4 = [[f64; 4]; 4];

pub fn look_at(eye: V3, target: V3, up: V3) -> M4 {
    let f = target.sub(eye).norm();
    let s = f.cross(up).norm();
    let u = s.cross(f);
    [
        [s.x, s.y, s.z, -s.dot(eye)],
        [u.x, u.y, u.z, -u.dot(eye)],
        [-f.x, -f.y, -f.z, f.dot(eye)],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Horizontal film-back (36 mm) to vertical FOV, matching a stills camera lens.
pub fn lens_to_fovy(lens_mm: f64, aspect: f64) -> f64 {
    let sensor_w = 36.0;
    let sensor_h = sensor_w / aspect.max(1e-6);
    2.0 * (sensor_h / (2.0 * lens_mm.max(1e-3))).atan()
}

pub fn xf(m: &M4, p: V3) -> [f64; 4] {
    [
        m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3],
        m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3],
        m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3],
        m[3][0] * p.x + m[3][1] * p.y + m[3][2] * p.z + m[3][3],
    ]
}

/// Rigid transform: rotate about Z, then translate.
pub fn rigid_z(p: V3, angle_rad: f64, offset: V3) -> V3 {
    let (s, c) = angle_rad.sin_cos();
    V3::new(
        p.x * c - p.y * s + offset.x,
        p.x * s + p.y * c + offset.y,
        p.z + offset.z,
    )
}
