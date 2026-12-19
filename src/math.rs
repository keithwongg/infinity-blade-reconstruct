use std::f32::consts::{FRAC_PI_3, PI};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3(pub [f32; 3]);

impl Vec3 {
    pub const ZERO: Self = Self([0.0, 0.0, 0.0]);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self([x, y, z])
    }

    pub const fn x(self) -> f32 {
        self.0[0]
    }

    pub const fn y(self) -> f32 {
        self.0[1]
    }

    pub const fn z(self) -> f32 {
        self.0[2]
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(self, rhs: Self) -> Self {
        Self([
            self.0[0] + rhs.0[0],
            self.0[1] + rhs.0[1],
            self.0[2] + rhs.0[2],
        ])
    }

    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, rhs: Self) -> Self {
        Self([
            self.0[0] - rhs.0[0],
            self.0[1] - rhs.0[1],
            self.0[2] - rhs.0[2],
        ])
    }

    pub fn scale(self, s: f32) -> Self {
        Self([self.0[0] * s, self.0[1] * s, self.0[2] * s])
    }

    pub fn dot(self, rhs: Self) -> f32 {
        self.0[0] * rhs.0[0] + self.0[1] * rhs.0[1] + self.0[2] * rhs.0[2]
    }

    pub fn cross(self, rhs: Self) -> Self {
        Self([
            self.0[1] * rhs.0[2] - self.0[2] * rhs.0[1],
            self.0[2] * rhs.0[0] - self.0[0] * rhs.0[2],
            self.0[0] * rhs.0[1] - self.0[1] * rhs.0[0],
        ])
    }

    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalize_or_zero(self) -> Self {
        let len = self.len();
        if len > 0.0 && len.is_finite() {
            self.scale(1.0 / len)
        } else {
            Self::ZERO
        }
    }

    pub fn lerp(self, rhs: Self, t: f32) -> Self {
        self.add(rhs.sub(self).scale(t))
    }
}

/// Unit quaternion `[x, y, z, w]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quat(pub [f32; 4]);

impl Quat {
    pub const IDENTITY: Self = Self([0.0, 0.0, 0.0, 1.0]);

    pub const fn from_xyzw(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self([x, y, z, w])
    }

    pub fn from_axis_angle(axis: Vec3, rad: f32) -> Self {
        let a = axis.normalize_or_zero();
        if a == Vec3::ZERO || !rad.is_finite() {
            return Self::IDENTITY;
        }
        let (s, c) = (rad * 0.5).sin_cos();
        Self([a.x() * s, a.y() * s, a.z() * s, c])
    }

    pub fn reconstruct_w(x: f32, y: f32, z: f32) -> Self {
        let w2 = 1.0 - (x * x + y * y + z * z);
        let w = if w2 > 0.0 { w2.sqrt() } else { 0.0 };
        Self([x, y, z, w]).normalize()
    }

    pub fn normalize(self) -> Self {
        let [x, y, z, w] = self.0;
        let len = (x * x + y * y + z * z + w * w).sqrt();
        if len > 1e-12 && len.is_finite() {
            let inv = 1.0 / len;
            Self([x * inv, y * inv, z * inv, w * inv])
        } else {
            Self::IDENTITY
        }
    }

    pub const fn conjugate(self) -> Self {
        Self([-self.0[0], -self.0[1], -self.0[2], self.0[3]])
    }

    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, rhs: Self) -> Self {
        let [ax, ay, az, aw] = self.0;
        let [bx, by, bz, bw] = rhs.0;
        Self([
            aw * bx + ax * bw + ay * bz - az * by,
            aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw,
            aw * bw - ax * bx - ay * by - az * bz,
        ])
    }

    pub fn rotate_vec3(self, v: Vec3) -> Vec3 {
        let [qx, qy, qz, qw] = self.0;
        let qv = Vec3::new(qx, qy, qz);
        let t = qv.cross(v).scale(2.0);
        v.add(t.scale(qw)).add(qv.cross(t))
    }

    pub fn slerp(self, rhs: Self, t: f32) -> Self {
        let [ax, ay, az, aw] = self.0;
        let [mut bx, mut by, mut bz, mut bw] = rhs.0;
        let mut dot = ax * bx + ay * by + az * bz + aw * bw;
        if dot < 0.0 {
            dot = -dot;
            bx = -bx;
            by = -by;
            bz = -bz;
            bw = -bw;
        }
        if dot > 0.9995 {
            return Self([
                ax + (bx - ax) * t,
                ay + (by - ay) * t,
                az + (bz - az) * t,
                aw + (bw - aw) * t,
            ])
            .normalize();
        }
        let theta = dot.clamp(-1.0, 1.0).acos();
        let sin_t = theta.sin();
        let s0 = ((1.0 - t) * theta).sin() / sin_t;
        let s1 = (t * theta).sin() / sin_t;
        Self([
            ax * s0 + bx * s1,
            ay * s0 + by * s1,
            az * s0 + bz * s1,
            aw * s0 + bw * s1,
        ])
    }
}

/// Column-major 4x4 matrix (`self.0[col][row]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4(pub [[f32; 4]; 4]);

impl Mat4 {
    pub const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);

    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, rhs: Self) -> Self {
        Self([
            self.mul_vec4(rhs.0[0]),
            self.mul_vec4(rhs.0[1]),
            self.mul_vec4(rhs.0[2]),
            self.mul_vec4(rhs.0[3]),
        ])
    }

    pub fn mul_vec4(self, v: [f32; 4]) -> [f32; 4] {
        let m = self.0;
        let mut out = [0.0; 4];
        for (row, slot) in out.iter_mut().enumerate() {
            *slot = m[0][row] * v[0] + m[1][row] * v[1] + m[2][row] * v[2] + m[3][row] * v[3];
        }
        out
    }

    pub const fn translation(t: Vec3) -> Self {
        Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [t.0[0], t.0[1], t.0[2], 1.0],
        ])
    }

    pub const fn scale(s: Vec3) -> Self {
        Self([
            [s.0[0], 0.0, 0.0, 0.0],
            [0.0, s.0[1], 0.0, 0.0],
            [0.0, 0.0, s.0[2], 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    pub fn rotation_x(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, s, 0.0],
            [0.0, -s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    pub fn rotation_y(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self([
            [c, 0.0, -s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    pub fn rotation_z(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self([
            [c, s, 0.0, 0.0],
            [-s, c, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    pub fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let aspect = if aspect.is_finite() && aspect > 0.01 {
            aspect
        } else {
            1.0
        };
        let fov = if fov_y_rad.is_finite() {
            fov_y_rad.clamp(0.01, PI - 0.01)
        } else {
            FRAC_PI_3
        };
        let near = if near.is_finite() && near > 1e-6 {
            near
        } else {
            0.1
        };
        let far = if far.is_finite() && far - near > 1e-6 {
            far
        } else {
            near + 100.0
        };
        let f = 1.0 / (fov * 0.5).tan();
        let z_scale = far / (near - far);
        Self([
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, z_scale, -1.0],
            [0.0, 0.0, near * z_scale, 0.0],
        ])
    }

    pub fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = target.sub(eye).normalize_or_zero();
        if f == Vec3::ZERO {
            return if eye.x().is_finite() && eye.y().is_finite() && eye.z().is_finite() {
                Self::translation(eye.scale(-1.0))
            } else {
                Self::IDENTITY
            };
        }
        let mut s = f.cross(up).normalize_or_zero();
        if s == Vec3::ZERO {
            let fallback_up = if f.y().abs() < 0.99 {
                Vec3::new(0.0, 1.0, 0.0)
            } else {
                Vec3::new(1.0, 0.0, 0.0)
            };
            s = f.cross(fallback_up).normalize_or_zero();
        }
        let u = s.cross(f);
        Self([
            [s.x(), u.x(), -f.x(), 0.0],
            [s.y(), u.y(), -f.y(), 0.0],
            [s.z(), u.z(), -f.z(), 0.0],
            [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
        ])
    }

    pub fn to_le_bytes(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        for (i, &val) in self.0.iter().flatten().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }

    pub fn from_trs(t: Vec3, r: Quat, s: Vec3) -> Self {
        let [x, y, z, w] = r.normalize().0;
        let (x2, y2, z2) = (x + x, y + y, z + z);
        let (xx, xy, xz) = (x * x2, x * y2, x * z2);
        let (yy, yz, zz) = (y * y2, y * z2, z * z2);
        let (wx, wy, wz) = (w * x2, w * y2, w * z2);
        Self([
            [(1.0 - (yy + zz)) * s.x(), (xy + wz) * s.x(), (xz - wy) * s.x(), 0.0],
            [(xy - wz) * s.y(), (1.0 - (xx + zz)) * s.y(), (yz + wx) * s.y(), 0.0],
            [(xz + wy) * s.z(), (yz - wx) * s.z(), (1.0 - (xx + yy)) * s.z(), 0.0],
            [t.x(), t.y(), t.z(), 1.0],
        ])
    }

    /// Exact inverse for an orthonormal rotation + translation rigid transform.
    pub fn inverse_rigid(self) -> Self {
        let m = self.0;
        let tx = m[3][0];
        let ty = m[3][1];
        let tz = m[3][2];
        let ix = -(m[0][0] * tx + m[0][1] * ty + m[0][2] * tz);
        let iy = -(m[1][0] * tx + m[1][1] * ty + m[1][2] * tz);
        let iz = -(m[2][0] * tx + m[2][1] * ty + m[2][2] * tz);
        Self([
            [m[0][0], m[1][0], m[2][0], 0.0],
            [m[0][1], m[1][1], m[2][1], 0.0],
            [m[0][2], m[1][2], m[2][2], 0.0],
            [ix, iy, iz, 1.0],
        ])
    }

    pub fn transform_point(self, p: Vec3) -> Vec3 {
        let v = self.mul_vec4([p.x(), p.y(), p.z(), 1.0]);
        Vec3::new(v[0], v[1], v[2])
    }

    pub fn transform_dir(self, d: Vec3) -> Vec3 {
        let v = self.mul_vec4([d.x(), d.y(), d.z(), 0.0]);
        Vec3::new(v[0], v[1], v[2])
    }
}

pub const UE3_TO_METERS: f32 = 0.01;

pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exp = u32::from((bits >> 10) & 0x1F);
    let frac = u32::from(bits & 0x03FF);
    let f32_bits = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            // Subnormal IEEE-754 half-precision float
            let mut m = frac;
            let mut e: i32 = -14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            sign | (((e + 127) as u32) << 23) | (m << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (frac << 13)
    } else {
        sign | ((exp + 112) << 23) | (frac << 13)
    };
    f32::from_bits(f32_bits)
}

/// Converts a UE3 left-handed Z-up centimeter position (`+X = Left`, `+Y = Front`, `+Z = Up`)
/// to WebGPU right-handed Y-up meters (`+X = Screen Right`, `+Y = Up`, `+Z = Toward Camera`)
/// via `(x, z, y) * 0.01` (`det = -1`). Characters face `+Z` toward the camera with their right-hand
/// weapon on screen-left (`-X`) and left-hand shield on screen-right (`+X`), and raw UE3 CW triangles
/// become WebGPU CCW directly.
pub fn ue3_pos_to_gl(p: [f32; 3]) -> [f32; 3] {
    [
        p[0] * UE3_TO_METERS,
        p[2] * UE3_TO_METERS,
        p[1] * UE3_TO_METERS,
    ]
}

/// Converts a UE3 Z-up direction/normal to WebGPU Y-up: `(x, z, y)`.
pub fn ue3_dir_to_gl(d: [f32; 3]) -> [f32; 3] {
    [d[0], d[2], d[1]]
}

/// Converts a UE3 `FRotator` (16-bit fixed-point angles: 65536 = 2*PI) to a UE3-space `Quat`.
/// Matches `FRotationMatrix` (`UnMath.h`): Yaw `+y` around `+Z`, Pitch `-p` around `+Y`, Roll `-r` around `+X`.
pub fn ue3_rotator_to_quat(pitch: i32, yaw: i32, roll: i32) -> Quat {
    let to_rad = std::f32::consts::TAU / 65536.0;
    let p = (pitch as f32) * to_rad;
    let y = (yaw as f32) * to_rad;
    let r = (roll as f32) * to_rad;
    let qz = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), y);
    let qy = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), -p);
    let qx = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -r);
    qz.mul(qy).mul(qx).normalize()
}

/// Converts a UE3 row-major `FMatrix` (row-vector convention `p * M_ue`) to a WebGPU column-major `Mat4`
/// satisfying `ue3_matrix_to_gl(M) * ue3_pos_to_gl(p) == ue3_pos_to_gl(p * M_ue)`.
pub fn ue3_matrix_to_gl(m: [f32; 16]) -> Mat4 {
    let r0 = [m[0], m[1], m[2]];
    let r1 = [m[4], m[5], m[6]];
    let r2 = [m[8], m[9], m[10]];
    let r3 = [m[12], m[13], m[14]];
    Mat4([
        [r0[0], r0[2], r0[1], 0.0],
        [r2[0], r2[2], r2[1], 0.0],
        [r1[0], r1[2], r1[1], 0.0],
        [
            r3[0] * UE3_TO_METERS,
            r3[2] * UE3_TO_METERS,
            r3[1] * UE3_TO_METERS,
            1.0,
        ],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_3};

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn all_finite(m: Mat4) -> bool {
        m.0.iter().flatten().all(|v| v.is_finite())
    }

    #[test]
    fn test_vec3_ops_and_zero_normalize() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(4.0, -5.0, 6.0);
        assert_eq!((a.x(), a.y(), a.z()), (1.0, 2.0, 3.0));
        assert_eq!(a.add(b), Vec3::new(5.0, -3.0, 9.0));
        assert_eq!(a.sub(b), Vec3::new(-3.0, 7.0, -3.0));
        assert_eq!(a.scale(2.0), Vec3::new(2.0, 4.0, 6.0));
        assert!(approx(a.dot(b), 12.0));

        let x = Vec3::new(1.0, 0.0, 0.0);
        let y = Vec3::new(0.0, 1.0, 0.0);
        let z = Vec3::new(0.0, 0.0, 1.0);
        assert_eq!(x.cross(y), z);
        assert_eq!(y.cross(z), x);
        assert_eq!(z.cross(x), y);

        let v = Vec3::new(3.0, 4.0, 0.0);
        assert!(approx(v.len(), 5.0));
        let n = v.normalize_or_zero();
        assert!(approx(n.x(), 0.6) && approx(n.y(), 0.8) && approx(n.z(), 0.0));

        let mid = Vec3::new(0.0, 2.0, 4.0).lerp(Vec3::new(4.0, 6.0, 0.0), 0.25);
        assert!(approx(mid.x(), 1.0) && approx(mid.y(), 3.0) && approx(mid.z(), 3.0));

        assert_eq!(Vec3::ZERO.normalize_or_zero(), Vec3::ZERO);
        assert_eq!(
            Vec3::new(f32::NAN, 1.0, 0.0).normalize_or_zero(),
            Vec3::ZERO
        );
        assert_eq!(
            Vec3::new(f32::INFINITY, 0.0, 0.0).normalize_or_zero(),
            Vec3::ZERO
        );
    }

    #[test]
    fn test_mat4_transforms_and_le_bytes() {
        let m = Mat4::translation(Vec3::new(10.0, 20.0, 30.0))
            .mul(Mat4::rotation_y(FRAC_PI_2))
            .mul(Mat4::scale(Vec3::new(2.0, 3.0, 4.0)));
        let p = m.mul_vec4([1.0, 0.0, 0.0, 1.0]);
        assert!(approx(p[0], 10.0));
        assert!(approx(p[1], 20.0));
        assert!(approx(p[2], 28.0));
        assert!(approx(p[3], 1.0));

        let rx = Mat4::rotation_x(FRAC_PI_2).mul_vec4([0.0, 1.0, 0.0, 1.0]);
        assert!(approx(rx[0], 0.0) && approx(rx[1], 0.0) && approx(rx[2], 1.0));
        let rz = Mat4::rotation_z(FRAC_PI_2).mul_vec4([1.0, 0.0, 0.0, 1.0]);
        assert!(approx(rz[0], 0.0) && approx(rz[1], 1.0) && approx(rz[2], 0.0));

        assert_eq!(Mat4::IDENTITY.mul(m), m);
        assert_eq!(m.mul(Mat4::IDENTITY), m);

        let cols = Mat4([
            [1.0, 2.0, 3.0, 4.0],
            [5.0, 6.0, 7.0, 8.0],
            [9.0, 10.0, 11.0, 12.0],
            [13.0, 14.0, 15.0, 16.0],
        ]);
        let bytes = cols.to_le_bytes();
        assert_eq!(&bytes[4..8], &2.0_f32.to_le_bytes());
        assert_eq!(&bytes[16..20], &5.0_f32.to_le_bytes());
        for (i, &val) in cols.0.iter().flatten().enumerate() {
            assert_eq!(&bytes[i * 4..i * 4 + 4], &val.to_le_bytes());
        }
    }

    #[test]
    fn test_perspective_rh_and_look_at_rh() {
        let near = 0.1_f32;
        let far = 100.0_f32;
        let aspect = 16.0 / 9.0;
        let proj = Mat4::perspective_rh(FRAC_PI_3, aspect, near, far);
        let p_near = proj.mul_vec4([0.0, 0.0, -near, 1.0]);
        let p_far = proj.mul_vec4([0.0, 0.0, -far, 1.0]);
        let p_mid = proj.mul_vec4([0.0, 0.0, -5.0, 1.0]);
        assert!(approx(p_near[2] / p_near[3], 0.0));
        assert!(approx(p_far[2] / p_far[3], 1.0));
        let z_mid = p_mid[2] / p_mid[3];
        assert!(z_mid > 0.0 && z_mid < 1.0);
        let y_top = (FRAC_PI_3 * 0.5).tan();
        let x_right = y_top * aspect;
        let p_corner = proj.mul_vec4([x_right, y_top, -1.0, 1.0]);
        assert!(approx(p_corner[0] / p_corner[3], 1.0));
        assert!(approx(p_corner[1] / p_corner[3], 1.0));

        let eye = Vec3::new(0.0, 2.0, 5.0);
        let target = Vec3::new(0.0, 1.0, 0.0);
        let up = Vec3::new(0.0, 1.0, 0.0);
        let view = Mat4::look_at_rh(eye, target, up);
        let t_view = view.mul_vec4([target.x(), target.y(), target.z(), 1.0]);
        let e_view = view.mul_vec4([eye.x(), eye.y(), eye.z(), 1.0]);
        let r_view = view.mul_vec4([1.0, 1.0, 0.0, 1.0]);
        let expected_dist = 26.0_f32.sqrt();
        assert!(approx(t_view[0], 0.0) && approx(t_view[1], 0.0));
        assert!(approx(t_view[2], -expected_dist) && approx(t_view[3], 1.0));
        assert!(approx(e_view[0], 0.0) && approx(e_view[1], 0.0) && approx(e_view[2], 0.0));
        assert!(approx(r_view[0], 1.0));

        assert!(all_finite(Mat4::perspective_rh(FRAC_PI_3, 0.0, near, far)));
        assert!(all_finite(Mat4::perspective_rh(FRAC_PI_3, -2.0, near, far)));
        assert!(all_finite(Mat4::perspective_rh(
            f32::NAN,
            f32::NAN,
            0.0,
            0.0
        )));
        assert!(all_finite(Mat4::look_at_rh(eye, eye, up)));
        assert!(all_finite(Mat4::look_at_rh(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        )));
    }

    #[test]
    fn test_quat_ops_slerp_and_trs_inverse() {
        let qx = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), FRAC_PI_2);
        let r = qx.rotate_vec3(Vec3::new(0.0, 1.0, 0.0));
        assert!(approx(r.x(), 0.0) && approx(r.y(), 0.0) && approx(r.z(), 1.0));

        let qz = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), FRAC_PI_2);
        let mid = Quat::IDENTITY.slerp(qz, 0.5);
        let rm = mid.rotate_vec3(Vec3::new(1.0, 0.0, 0.0));
        let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
        assert!(approx(rm.x(), inv_sqrt2) && approx(rm.y(), inv_sqrt2) && approx(rm.z(), 0.0));

        // Opposite-hemisphere slerp takes shortest path.
        let neg_qz = Quat([-qz.0[0], -qz.0[1], -qz.0[2], -qz.0[3]]);
        let mid2 = Quat::IDENTITY.slerp(neg_qz, 0.5);
        let rm2 = mid2.rotate_vec3(Vec3::new(1.0, 0.0, 0.0));
        assert!(approx(rm2.x(), inv_sqrt2) && approx(rm2.y(), inv_sqrt2) && approx(rm2.z(), 0.0));

        // Reconstruct W
        let qrec = Quat::reconstruct_w(qx.0[0], qx.0[1], qx.0[2]);
        assert!(approx(qrec.0[3], qx.0[3].abs()));

        // TRS and inverse_rigid round-trip
        let m = Mat4::from_trs(Vec3::new(3.0, -4.0, 5.0), qx.mul(qz), Vec3::new(1.0, 1.0, 1.0));
        let inv = m.inverse_rigid();
        let prod = m.mul(inv);
        for c in 0..4 {
            for r_i in 0..4 {
                let want = if c == r_i { 1.0 } else { 0.0 };
                assert!(approx(prod.0[c][r_i], want));
            }
        }
    }

    #[test]
    fn test_f16_and_ue3_coord_conversion() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert_eq!(f16_to_f32(0xC100), -2.5);
        assert!(approx(f16_to_f32(0x3800), 0.5));
        assert!(f16_to_f32(0x7C00).is_infinite());
        assert!(f16_to_f32(0x7E00).is_nan());
        // Subnormal 2^-24
        assert!(f16_to_f32(0x0001) > 0.0 && f16_to_f32(0x0001) < 1e-6);

        // Algebraic identity: ue3_matrix_to_gl(M) * ue3_pos_to_gl(p) == ue3_pos_to_gl(p * M_ue)
        let m_ue: [f32; 16] = [
            0.0, 2.0, 0.0, 0.0, // row 0
            -1.0, 0.0, 0.5, 0.0, // row 1
            0.0, 0.0, 3.0, 0.0, // row 2
            100.0, -200.0, 300.0, 1.0, // row 3 (translation)
        ];
        let p_ue = [10.0_f32, 20.0, 30.0];
        let p_ue_xf = [
            p_ue[0] * m_ue[0] + p_ue[1] * m_ue[4] + p_ue[2] * m_ue[8] + m_ue[12],
            p_ue[0] * m_ue[1] + p_ue[1] * m_ue[5] + p_ue[2] * m_ue[9] + m_ue[13],
            p_ue[0] * m_ue[2] + p_ue[1] * m_ue[6] + p_ue[2] * m_ue[10] + m_ue[14],
        ];
        let rhs = ue3_pos_to_gl(p_ue_xf);
        let p_gl = ue3_pos_to_gl(p_ue);
        let lhs = ue3_matrix_to_gl(m_ue).mul_vec4([p_gl[0], p_gl[1], p_gl[2], 1.0]);
        assert!(approx(lhs[0], rhs[0]));
        assert!(approx(lhs[1], rhs[1]));
        assert!(approx(lhs[2], rhs[2]));
    }
}
