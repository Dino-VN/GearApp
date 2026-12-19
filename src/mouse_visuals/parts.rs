//! Shared by the offline packer and the CPU rasterizer. All distances below
//! use a common 64.245 × 39.931 × 127.671 reference box (+Z nose, +X thumb).
//! Only classification is normalized. Rendering keeps each scan’s proportions.
pub const PART_BOTTOM_BASE: u8 = 0;
pub const PART_TOP_SHELL: u8 = 1;
pub const PART_SCROLL_WHEEL: u8 = 2;
pub const PART_LEFT_CLICK: u8 = 3;
pub const PART_RIGHT_CLICK: u8 = 4;
pub const PART_SIDE_FORWARD: u8 = 5;
pub const PART_SIDE_BACK: u8 = 6;

pub fn reference_scale(min: [f32; 3], max: [f32; 3]) -> [f32; 3] {
    let extent = [64.245, 39.931, 127.671];
    std::array::from_fn(|i| extent[i] / (max[i] - min[i]).max(1e-6))
}

#[inline]
pub fn reference_point(p: [f32; 3], scale: [f32; 3]) -> [f32; 3] {
    [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]]
}

// Signed distance to a filleted opening. Negative distances are inside.
#[inline]
fn rounded_box(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let a = x.abs() - w + r;
    let b = y.abs() - h + r;
    if a.min(b) <= 0.0 {
        a.max(b) - r
    } else {
        (a * a + b * b).sqrt() - r
    }
}

#[inline]
fn crease(distance: f32, width: f32) -> f32 {
    0.035 + 0.965 * ((distance.abs() - width) * 3.5).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    X1,
    A9,
    F1,
    R1,
}

impl Shape {
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "x1" | "x1-v2" | "x1-v2-standard" => Some(Self::X1),
            "a9" => Some(Self::A9),
            "f1" | "f1-v3" => Some(Self::F1),
            "r1" => Some(Self::R1),
            _ => None,
        }
    }

    // Rounded outlines measured on the thumb side of each scan. Follow the
    // slope of the button row instead of coloring a rectangle on the flank.
    #[inline]
    fn thumb(self, y: f32, z: f32) -> (u8, f32) {
        let (forward, center, height, slope, curve, half_len, half_height) = match self {
            Self::X1 if z > 8.5 => (true, 18.1, 0.06, 0.19, 0.003, 8.35, 2.92),
            Self::X1 => (false, -1.1, 2.05, 0.038, 0.005, 8.45, 2.92),
            Self::F1 if z > 7.0 => (true, 17.0, 1.36, 0.196, 0.003, 8.65, 2.65),
            Self::F1 => (false, -3.4, 3.52, 0.01, 0.003, 8.95, 2.65),
            Self::A9 if z > 4.0 => (true, 13.5, 1.14, 0.236, 0.004, 8.45, 2.72),
            Self::A9 => (false, -5.9, 2.92, -0.015, 0.004, 8.85, 2.72),
            Self::R1 if z > 7.0 => (true, 15.9, 0.62, 0.194, 0.002, 7.87, 2.65),
            Self::R1 => (false, -2.8, 3.39, 0.106, 0.004, 8.6, 2.65),
        };
        let dz = z - center;
        let distance = rounded_box(
            dz,
            y - height + slope * dz + curve * dz * dz,
            half_len,
            half_height,
            1.15,
        );
        (
            if forward {
                PART_SIDE_FORWARD
            } else {
                PART_SIDE_BACK
            },
            distance,
        )
    }

    /// Returns the pick ID and the fraction of light reaching the surface.
    #[inline]
    pub fn surface(self, [x, y, z]: [f32; 3], n: [f32; 3]) -> (u8, f32) {
        if y < -16.75 {
            return (PART_BOTTOM_BASE, crease(y + 16.75, 0.07));
        }
        let ax = x.abs();
        if x > 28.65 && (-16.0..27.5).contains(&z) && (-5.0..7.0).contains(&y) {
            let (id, d) = self.thumb(y, z);
            if d < 0.0 {
                return (id, crease(d, 0.02));
            }
            if d < 0.5 {
                return (PART_TOP_SHELL, crease(d, 0.12));
            }
        }

        let mut ao = crease(y + 16.75, 0.07);
        if z < 5.0 || y < -10.0 || (y < -6.0 && z < 48.8) {
            return (PART_TOP_SHELL, ao);
        }
        let dz = z - 10.0;
        // Outer lip in side view and curved rear split in plan view.
        let (lip, rear_edge) = match self {
            Self::X1 => (
                7.78 - 0.118 * dz - 0.00365 * dz * dz,
                7.85 + 0.0027 * ax * ax + 0.22 * (ax - 25.0).max(0.0).powi(2),
            ),
            Self::A9 => (
                9.44 - 0.235 * dz - 0.0037 * dz * dz,
                5.92 + 0.31 * (ax - 23.5).max(0.0).powi(2),
            ),
            Self::F1 => (
                8.34 - 0.203 * dz - 0.00425 * dz * dz,
                8.36 + 0.19 * (ax - 24.5).max(0.0).powi(2),
            ),
            Self::R1 => (
                7.96 - 0.16 * dz - 0.00195 * dz * dz,
                8.39 + 0.155 * (ax - 24.2).max(0.0).powi(2),
            ),
        };
        if y < lip - 0.45 && (ax > 5.5 || z < 26.0) {
            return (PART_TOP_SHELL, ao);
        }
        let rear = z - rear_edge;
        if ax > 26.0 && rear > 0.0 && z < 54.0 {
            ao *= crease(y - lip, 0.06);
        }
        ao *= crease(rear, 0.19);
        if rear < 0.0 {
            return (PART_TOP_SHELL, ao);
        }

        if ax < 5.5 {
            let (well_z, half_len, half_width, axle_z, axle_y, tread, center_width, nose_y) =
                match self {
                    Self::X1 => (39.0, 9.82, 4.57, 36.2, -0.6, 4.04, 4.74, 4.05),
                    Self::A9 => (39.05, 10.70, 4.34, 36.9, 0.46, 3.96, 4.10, 2.35),
                    Self::F1 => (40.1, 10.55, 4.48, 37.5, -3.10, 3.9, 4.65, 0.48),
                    Self::R1 => (37.25, 10.90, 4.32, 34.4, -0.72, 3.89, 4.40, 3.25),
                };
            let nose = z - (well_z + half_len);
            if nose > 0.0 {
                let edge = center_width + 0.009 * nose;
                if ax < edge {
                    return (PART_TOP_SHELL, crease(ax - edge, 0.14));
                }
                let height = nose_y - 0.53 * nose;
                if y < height - 0.75 {
                    return (PART_TOP_SHELL, 0.09);
                }
            }
            // The wheel sits below the rear lip of the trench. Bound its rubber
            // crown by both the axle radius and the rounded cutout in the shell.
            let opening = rounded_box(x, z - well_z, half_width, half_len, 1.75);
            if opening < 0.0 {
                let radial2 = (z - axle_z).powi(2) + (y - axle_y).powi(2);
                let outer_radius2 = match self {
                    Self::X1 => 174.0,
                    Self::A9 | Self::F1 => 181.0,
                    Self::R1 => 194.0,
                };
                if ax < tread && (109.0..=outer_radius2).contains(&radial2) && y > axle_y + 0.9 {
                    return (PART_SCROLL_WHEEL, 1.0 - 0.45 * n[0].abs());
                }
                return (PART_TOP_SHELL, 0.003);
            }
            let split = if z < well_z - half_len {
                ax
            } else {
                (ax - center_width).abs()
            };
            ao *= crease(split.min(opening), 0.20);
            if (z >= well_z - half_len && ax < center_width) || ax < 0.22 {
                return (PART_TOP_SHELL, ao);
            }
        }

        (
            if x > 0.0 {
                PART_LEFT_CLICK
            } else {
                PART_RIGHT_CLICK
            },
            ao,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chassis_split_is_independent_of_normal_and_triangle() {
        for n in [[0., -1., 0.], [1., 0., 0.], [0., 1., 0.]] {
            for z in [-45., 0., 45.] {
                assert_eq!(Shape::X1.surface([27., -16.76, z], n).0, PART_BOTTOM_BASE);
                assert_eq!(Shape::X1.surface([27., -16.74, z], n).0, PART_TOP_SHELL);
            }
        }
    }

    #[test]
    fn shape_specific_wheel_and_thumb_positions() {
        for (shape, crown, back, gap, front) in [
            (
                Shape::A9,
                [0., 13.5, 37.],
                [30.5, 2.8, -6.],
                4.,
                [31., 1.2, 13.5],
            ),
            (
                Shape::F1,
                [0., 10., 37.5],
                [31., 3.6, -3.4],
                7.,
                [31.5, 1.4, 17.],
            ),
            (
                Shape::R1,
                [0., 12.9, 34.4],
                [31., 3.4, -2.8],
                7.,
                [31., 0.6, 15.9],
            ),
        ] {
            let up = [0., 1., 0.];
            assert_eq!(shape.surface(crown, up).0, PART_SCROLL_WHEEL);
            assert_eq!(
                shape.surface([5.8, crown[1], crown[2]], up).0,
                PART_LEFT_CLICK
            );
            assert_eq!(shape.surface(back, up).0, PART_SIDE_BACK);
            assert_eq!(shape.surface(front, up).0, PART_SIDE_FORWARD);
            assert_eq!(shape.surface([30., 2., gap], up).0, PART_TOP_SHELL);
        }
    }

    #[test]
    fn x1_picks_follow_the_scan() {
        let up = [0., 1., 0.];
        for (point, expected) in [
            ([0., 12.2, 36.], PART_SCROLL_WHEEL),
            ([0., 13.4, 28.], PART_TOP_SHELL),
            ([4.4, 9.9, 36.], PART_TOP_SHELL),
            ([0., -1.2, 52.], PART_TOP_SHELL),
            ([5.5, 9.8, 36.], PART_LEFT_CLICK),
            ([-5.5, 9.8, 36.], PART_RIGHT_CLICK),
            ([0., 15.9, 20.], PART_TOP_SHELL),
            ([20., 15., 8.], PART_TOP_SHELL),
            ([20., 14., 10.], PART_LEFT_CLICK),
            ([31., 2., 0.], PART_SIDE_BACK),
            ([30., 1., 8.5], PART_TOP_SHELL),
            ([31.4, 0., 18.], PART_SIDE_FORWARD),
            ([-31., 0., 18.], PART_TOP_SHELL),
        ] {
            assert_eq!(Shape::X1.surface(point, up).0, expected, "point {point:?}");
        }
    }
}
