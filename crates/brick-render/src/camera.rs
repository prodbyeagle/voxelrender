use brick_core::{Pod, Vec3, math::vec3};

/// A free-flying camera. Angles are in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// In world voxels. `f32` would get too coarse far away from the origin.
    pub position: [f64; 3],
    /// 0 looks along -z. Positive turns right.
    pub yaw: f32,
    /// Positive looks up.
    pub pitch: f32,
    /// Vertical field of view.
    pub fov: f32,
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        let (sin, cos) = self.yaw.sin_cos();
        vec3(
            sin * self.pitch.cos(),
            self.pitch.sin(),
            -cos * self.pitch.cos(),
        )
    }

    /// Always horizontal.
    pub fn right(&self) -> Vec3 {
        let (sin, cos) = self.yaw.sin_cos();
        vec3(cos, 0.0, sin)
    }

    /// Turns by an angle, stopping just short of straight up and down.
    pub fn turn(&mut self, yaw: f32, pitch: f32) {
        self.yaw = (self.yaw + yaw) % std::f32::consts::TAU;
        self.pitch = (self.pitch + pitch).clamp(-1.55, 1.55);
    }

    /// Moves by an offset in voxels.
    pub fn move_by(&mut self, offset: Vec3) {
        for (position, offset) in self.position.iter_mut().zip(offset.to_array()) {
            *position += f64::from(offset);
        }
    }

    /// The voxel the camera is in.
    pub fn voxel(&self) -> [i32; 3] {
        self.position.map(|p| p.floor() as i32)
    }

    /// The view for shaders, which count positions from `base`.
    /// Pixels shift by this fraction of one, differently in every frame. Over time, each pixel then
    /// sees everything it covers, which is what makes edges smooth.
    pub(crate) fn jitter(index: u32) -> [f32; 2] {
        let halton = |base: u32| {
            let (mut i, mut scale, mut value) = (index % 32 + 1, 1.0, 0.0);
            while i > 0 {
                scale /= base as f32;
                value += scale * (i % base) as f32;
                i /= base;
            }
            value - 0.5
        };
        [halton(2), halton(3)]
    }

    pub(crate) fn view(&self, base: [i32; 3], aspect: f32) -> View {
        let (forward, right) = (self.forward(), self.right());
        let half_height = (self.fov * 0.5).tan();
        let local = |a: usize| (self.position[a] - f64::from(base[a])) as f32;
        View {
            position: [local(0), local(1), local(2), 0.0],
            right: (right * (half_height * aspect)).extend(0.0),
            up: (right.cross(forward) * half_height).extend(0.0),
            forward: forward.extend(0.0),
        }
    }
}

/// `Camera` in `shaders/common.metal`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    position: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
}

unsafe impl Pod for View {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_form_a_right_handed_frame() {
        let mut camera = Camera {
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            fov: 1.0,
        };
        assert_eq!(camera.right().cross(camera.forward()), vec3(0.0, 1.0, 0.0));
        camera.turn(0.7, 9.0);
        assert!(camera.forward().y > 0.999);
        assert!(camera.right().dot(camera.forward()).abs() < 1e-6);
    }
}
