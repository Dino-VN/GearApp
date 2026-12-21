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
pub const PART_SNIPER: u8 = 7;
pub const PART_DPI_DOWN: u8 = 8;
pub const PART_DPI_UP: u8 = 9;
pub const PART_PROFILE_BTN: u8 = 10;
pub const PART_COUNT: usize = 11;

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

/// Signed distance to a convex 2D polygon given in CCW or CW order (negative = inside).
#[inline]
fn convex_poly_sdf<const N: usize>(px: f32, py: f32, verts: &[(f32, f32); N]) -> f32 {
    // Compute signed area once so edge winding is always outward-normal consistent.
    let mut area2 = 0.0f32;
    for i in 0..N {
        let (x0, y0) = verts[i];
        let (x1, y1) = verts[(i + 1) % N];
        area2 += x0 * y1 - x1 * y0;
    }
    let sign = if area2 >= 0.0 { 1.0 } else { -1.0 };
    let mut max_d = f32::NEG_INFINITY;
    for i in 0..N {
        let (x0, y0) = verts[i];
        let (x1, y1) = verts[(i + 1) % N];
        let ex = x1 - x0;
        let ey = y1 - y0;
        let len = (ex * ex + ey * ey).sqrt().max(1e-6);
        // Outward normal for CCW polygon is (ey, -ex) / len.
        let nx = sign * ey / len;
        let ny = -sign * ex / len;
        let d = (px - x0) * nx + (py - y0) * ny;
        if d > max_d {
            max_d = d;
        }
    }
    max_d
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    X1,
    A9,
    F1,
    R1,
    G502X,
    G502Hero,
}

impl Shape {
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "x1" | "x1-v2" | "x1-v2-standard" => Some(Self::X1),
            "a9" => Some(Self::A9),
            "f1" | "f1-v3" => Some(Self::F1),
            "r1" => Some(Self::R1),
            "g502-x" => Some(Self::G502X),
            "g502-hero" => Some(Self::G502Hero),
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
            Self::G502X | Self::G502Hero => unreachable!(),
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

    /// Surface segmentation matched directly to the real 3D CAD button seams on
    /// the Logitech G502 HERO and G502 X scans (exact convex-polygon contours in
    /// the normalized reference box, where the left thumb-rest wing shifts the
    /// spine centerline to `x ≈ -4.3` on HERO and `-4.7` on X).
    ///
    /// Note on the two center buttons behind the scroll wheel:
    /// - The front one (`z ≈ 11.5..21.2`) is the **mechanical free-spin ratchet
    ///   toggle** (hardware-only, not remappable) -> kept as shell.
    /// - The rear one (`z ≈ -1.8..6.8`) is the programmable **G9 Profile Cycle**
    ///   button -> mapped to `PART_PROFILE_BTN`.
    #[inline]
    fn surface_g502(self, [x, y, z]: [f32; 3], n: [f32; 3]) -> (u8, f32) {
        let ao_base = crease(y + 16.75, 0.07);
        let is_hero = self == Self::G502Hero;
        let cx = if is_hero { -4.3 } else { -4.7 };
        let rel_x = x - cx;
        let ax = rel_x.abs();

        // 1) G6 Sniper / DPI Shift paddle on the vertical lower-front thumb wall (+X).
        // Require outward side normal so it never spills onto the horizontal thumb wing.
        let sniper_min_x = if is_hero { 16.0 } else { 14.5 };
        if x > sniper_min_x && n[0] > 0.38 && (11.0..34.0).contains(&z) && (-12.5..1.5).contains(&y)
        {
            let d = if is_hero {
                convex_poly_sdf(
                    z,
                    y,
                    &[(17.8, -2.6), (27.4, -2.4), (27.0, -9.8), (15.8, -8.8)],
                )
            } else {
                convex_poly_sdf(
                    z,
                    y,
                    &[(14.4, -1.6), (30.0, -4.4), (29.5, -9.6), (13.0, -10.8)],
                )
            };
            if d < 0.0 {
                return (PART_SNIPER, ao_base);
            }
        }

        // 2) G4 (Back) & G5 (Forward) angled thumb buttons (+X flank).
        if x > 17.0 && n[0] > 0.30 && (-13.0..26.0).contains(&z) && (-2.5..10.5).contains(&y) {
            let d_back = if is_hero {
                convex_poly_sdf(
                    z,
                    y,
                    &[(-9.4, 7.5), (4.0, 5.7), (3.4, 2.2), (-9.0, 4.4)],
                )
            } else {
                convex_poly_sdf(
                    z,
                    y,
                    &[(-10.2, 6.8), (4.0, 5.4), (3.4, 1.9), (-9.6, 3.9)],
                )
            };
            if d_back < 0.0 {
                return (PART_SIDE_BACK, ao_base);
            }
            let d_fwd = if is_hero {
                convex_poly_sdf(
                    z,
                    y,
                    &[(5.0, 5.4), (20.4, 3.0), (19.6, -0.7), (4.4, 2.0)],
                )
            } else {
                convex_poly_sdf(
                    z,
                    y,
                    &[(5.0, 5.1), (20.8, 2.8), (19.8, -0.8), (4.4, 1.7)],
                )
            };
            if d_fwd < 0.0 {
                return (PART_SIDE_FORWARD, ao_base);
            }
        }

        // 3) Center spine: Scroll wheel + rear G9 Profile Cycle button
        //    (mechanical ratchet toggle at z ≈ 11.5..21.2 stays shell).
        let (wheel_z, wheel_hl, wheel_hw, g9_z, g9_hl, g9_hw) = if is_hero {
            (35.75, 11.25, 3.5, 3.0, 3.8, 2.1)
        } else {
            (34.75, 11.25, 3.4, 2.1, 3.9, 2.15)
        };

        // G9 Profile Cycle button (the rear one of the two buttons behind the wheel).
        if ax < g9_hw + 0.6
            && (g9_z - g9_hl - 0.5..g9_z + g9_hl + 0.5).contains(&z)
            && y > 13.0
            && n[1] > 0.35
        {
            let d = rounded_box(rel_x, z - g9_z, g9_hw, g9_hl, 0.7);
            if d < 0.0 {
                return (PART_PROFILE_BTN, ao_base);
            }
        }

        // Scroll wheel & recessed wheel trench.
        let well_d = rounded_box(rel_x, z - wheel_z, wheel_hw + 1.15, wheel_hl + 1.1, 1.3);
        if well_d < 0.0 && y > 3.0 {
            let wheel_d = rounded_box(rel_x, z - wheel_z, wheel_hw, wheel_hl, 0.95);
            if wheel_d < 0.0 && y > 6.5 && n[1] > -0.2 {
                return (PART_SCROLL_WHEEL, 1.0 - 0.30 * n[0].abs());
            }
            return (PART_TOP_SHELL, 0.35);
        }

        // 4) G7 (DPI Down, rear) & G8 (DPI Up, front) blades along LMB outer-left edge (+X).
        if x > 9.5 && x < 23.0 && (17.0..50.0).contains(&z) && y > -1.0 && n[1] > 0.35 {
            let d_down = if is_hero {
                convex_poly_sdf(
                    x,
                    z,
                    &[(14.4, 20.6), (19.0, 19.2), (18.8, 32.6), (13.3, 32.8)],
                )
            } else {
                convex_poly_sdf(
                    x,
                    z,
                    &[(13.2, 19.8), (18.0, 18.4), (17.6, 32.4), (12.4, 32.6)],
                )
            };
            if d_down < 0.0 {
                return (PART_DPI_DOWN, ao_base);
            }
            let d_up = if is_hero {
                convex_poly_sdf(
                    x,
                    z,
                    &[(13.1, 34.4), (18.9, 34.2), (17.3, 48.2), (11.7, 47.6)],
                )
            } else {
                convex_poly_sdf(
                    x,
                    z,
                    &[(12.2, 34.2), (17.6, 34.0), (16.1, 47.8), (10.7, 47.2)],
                )
            };
            if d_up < 0.0 {
                return (PART_DPI_UP, ao_base);
            }
        }

        // 5) LMB & RMB primary paddles matching the real CAD seams and outer edges.
        if z > 8.0 && n[1] > 0.28 {
            let dz = z - 10.0;
            let lip = (if is_hero { 7.4 } else { 7.0 }) - 0.19 * dz - 0.0020 * dz * dz;
            if y >= lip {
                if rel_x > 0.0 {
                    // LMB (+X side): rear+mid body alongside G7/G8 & wheel + front nose extension.
                    let d_lmb = if is_hero {
                        let d_main = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (0.2, 14.2),
                                (13.4, 17.6),
                                (11.2, 48.0),
                                (0.2, 47.2),
                            ],
                        );
                        let d_tip = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-3.6, 47.2),
                                (11.2, 47.8),
                                (15.4, 49.0),
                                (12.6, 59.5),
                                (6.0, 64.5),
                                (-3.6, 64.5),
                            ],
                        );
                        d_main.min(d_tip)
                    } else {
                        let d_main = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-0.2, 13.5),
                                (12.4, 17.2),
                                (10.2, 47.6),
                                (-0.2, 46.2),
                            ],
                        );
                        let d_tip = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-4.0, 46.2),
                                (10.2, 47.2),
                                (14.5, 48.6),
                                (11.4, 59.5),
                                (5.0, 64.5),
                                (-4.0, 64.5),
                            ],
                        );
                        d_main.min(d_tip)
                    };
                    if d_lmb < 0.0 {
                        return (PART_LEFT_CLICK, ao_base);
                    }
                } else {
                    // RMB (-X side): wide paddle sweeping back along the right flank.
                    let d_rmb = if is_hero {
                        let d_main = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-8.8, 12.2),
                                (-8.8, 47.2),
                                (-24.5, 53.0),
                                (-29.5, 34.0),
                                (-28.5, 16.5),
                            ],
                        );
                        let d_tip = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-5.0, 47.2),
                                (-5.0, 64.5),
                                (-16.0, 63.5),
                                (-24.5, 53.0),
                                (-8.8, 47.0),
                            ],
                        );
                        d_main.min(d_tip)
                    } else {
                        let d_main = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-9.2, 11.5),
                                (-9.2, 46.2),
                                (-26.5, 52.0),
                                (-31.0, 33.0),
                                (-29.8, 16.0),
                            ],
                        );
                        let d_tip = convex_poly_sdf(
                            x,
                            z,
                            &[
                                (-5.4, 46.2),
                                (-5.4, 64.5),
                                (-17.5, 63.5),
                                (-26.5, 52.0),
                                (-9.2, 46.0),
                            ],
                        );
                        d_main.min(d_tip)
                    };
                    if d_rmb < 0.0 {
                        return (PART_RIGHT_CLICK, ao_base);
                    }
                }
            }
        }

        (PART_TOP_SHELL, ao_base)
    }

    /// Returns the pick ID and the fraction of light reaching the surface.
    #[inline]
    pub fn surface(self, [x, y, z]: [f32; 3], n: [f32; 3]) -> (u8, f32) {
        if y < -16.75 {
            return (PART_BOTTOM_BASE, crease(y + 16.75, 0.07));
        }
        if matches!(self, Self::G502X | Self::G502Hero) {
            return self.surface_g502([x, y, z], n);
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
            Self::G502X | Self::G502Hero => unreachable!(),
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
                    Self::G502X | Self::G502Hero => unreachable!(),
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
                    Self::G502X | Self::G502Hero => unreachable!(),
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

    #[test]
    fn g502_profiles_pick_click_wheel_and_thumb_regions() {
        let up = [0., 1., 0.];
        let side = [0.95, 0.1, 0.];
        for shape in [Shape::G502X, Shape::G502Hero] {
            assert_eq!(shape.surface([-4.4, 14.0, 35.], up).0, PART_SCROLL_WHEEL);
            assert_eq!(shape.surface([5.0, 8.0, 38.], up).0, PART_LEFT_CLICK);
            assert_eq!(shape.surface([-16.0, 6.0, 38.], up).0, PART_RIGHT_CLICK);
            assert_eq!(shape.surface([22.0, 4.8, -3.0], side).0, PART_SIDE_BACK);
            assert_eq!(shape.surface([22.5, 2.2, 12.0], side).0, PART_SIDE_FORWARD);
            assert_eq!(shape.surface([18.5, -5.5, 22.0], side).0, PART_SNIPER);
            assert_eq!(shape.surface([15.5, 11.0, 26.0], up).0, PART_DPI_DOWN);
            assert_eq!(shape.surface([14.5, 6.0, 41.0], up).0, PART_DPI_UP);
            // Mechanical ratchet toggle right behind wheel stays non-remappable shell
            assert_eq!(shape.surface([-4.4, 17.5, 16.0], up).0, PART_TOP_SHELL);
            // Rear G9 Profile Cycle button behind ratchet toggle
            assert_eq!(shape.surface([-4.4, 18.5, 2.5], up).0, PART_PROFILE_BTN);
            assert_eq!(shape.surface([0., -17.0, 20.], up).0, PART_BOTTOM_BASE);
        }
    }
}
