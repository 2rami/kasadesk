use super::{mat, Mesh};
use crate::scene::{catalog::Geometry, lod::IndexedModel};
use glam::{vec2, vec3, Vec2, Vec3};
use std::f32::consts::TAU;

const MM_PER_UNIT: f32 = 127.0;
const SATELLITE: Vec3 = vec3(166.0, 148.0, 118.0);
const SUBWOOFER: Vec3 = vec3(255.0, 404.0, 207.0);
const SHELL: [u8; 3] = [31, 33, 36];
const EDGE: [u8; 3] = [46, 49, 53];
const RECESS: [u8; 3] = [16, 17, 19];
const CLOTH: [u8; 3] = [39, 41, 44];
const LENS: [u8; 3] = [80, 83, 87];
const SEGMENTS: usize = 48;

pub(in crate::scene) const SATELLITE_HALF: Vec3 = vec3(
    SATELLITE.x / (2.0 * MM_PER_UNIT),
    SATELLITE.y / (2.0 * MM_PER_UNIT),
    SATELLITE.z / (2.0 * MM_PER_UNIT),
);
pub(in crate::scene) const SUBWOOFER_HALF: Vec3 = vec3(
    SUBWOOFER.x / (2.0 * MM_PER_UNIT),
    SUBWOOFER.y / (2.0 * MM_PER_UNIT),
    SUBWOOFER.z / (2.0 * MM_PER_UNIT),
);
pub(in crate::scene) const FRONT_LIGHT: Vec3 =
    vec3(50.0 / MM_PER_UNIT, 8.0 / MM_PER_UNIT, 49.0 / MM_PER_UNIT);

fn bezier([a, b, c, d]: [Vec2; 4], t: f32) -> Vec2 {
    let middle = b.lerp(c, t);
    a.lerp(b, t)
        .lerp(middle, t)
        .lerp(middle.lerp(c.lerp(d, t), t), t)
}

fn stand(m: &mut Mesh) {
    let curves = [
        [
            vec2(-12.0, 147.0),
            vec2(27.0, 147.0),
            vec2(49.0, 100.0),
            vec2(70.0, 67.0),
        ],
        [
            vec2(70.0, 67.0),
            vec2(80.0, 51.0),
            vec2(83.0, 40.0),
            vec2(83.0, 29.0),
        ],
        [
            vec2(83.0, 29.0),
            vec2(83.0, 3.0),
            vec2(47.0, 0.0),
            vec2(-13.0, 0.0),
        ],
        [
            vec2(-13.0, 0.0),
            vec2(-56.0, 0.0),
            vec2(-83.0, 27.0),
            vec2(-83.0, 72.0),
        ],
        [
            vec2(-83.0, 72.0),
            vec2(-83.0, 118.0),
            vec2(-55.0, 147.0),
            vec2(-12.0, 147.0),
        ],
    ];
    let anchor = vec2(-8.0, 56.0);
    let outline = |i: usize| bezier(curves[(i / 12) % curves.len()], (i % 12) as f32 / 12.0);
    // The inset leaves the lit opening visible at both ends of the tapered stand.
    let point = |i: usize, depth: f32, scale: f32, lift: f32| {
        let p = anchor + (outline(i) - anchor) * scale;
        vec3(p.x, p.y + lift, depth)
    };
    let cross_section = [
        (48.0, 0.99, 0.0),
        (45.0, 1.0, 0.0),
        (-32.0, 0.75, -14.0),
        (-36.0, 0.72, -13.0),
        (-36.0, 0.65, -13.0),
        (-32.0, 0.68, -14.0),
        (45.0, 0.90, 0.0),
        (48.0, 0.91, 0.0),
        (48.0, 0.99, 0.0),
    ];
    for (side, rings) in cross_section.windows(2).enumerate() {
        let [(az, a, ay), (bz, b, by)] = [rings[0], rings[1]];
        let color = match side {
            0 | 7 => EDGE,
            4..=6 => RECESS,
            _ => SHELL,
        };
        for i in 0..curves.len() * 12 {
            let j = i + 1;
            m.quad(
                [
                    point(i, az, a, ay),
                    point(j, az, a, ay),
                    point(j, bz, b, by),
                    point(i, bz, b, by),
                ],
                color,
                mat::SOLID,
            );
        }
    }
}

fn profile(m: &mut Mesh, centers: [Vec2; 2], rings: &[(f32, f32)], color: [u8; 3], material: f32) {
    let point = |(z, radius): (f32, f32), i: usize| {
        let a = i as f32 * TAU / SEGMENTS as f32;
        let (sin, cos) = a.sin_cos();
        let c = centers[0].lerp(centers[1], ((z + 59.0) / 118.0_f32).clamp(0.0, 1.0));
        vec3(c.x + radius * cos, c.y + radius * sin, z)
    };
    for (ring, pair) in rings.windows(2).enumerate() {
        for i in 0..SEGMENTS {
            let vertex = |row: usize, col: usize| {
                let p = point(rings[row], col);
                let tangent = point((p.z, 1.0), col + 1) - point((p.z, 1.0), col + SEGMENTS - 1);
                let previous = point(rings[row.saturating_sub(1)], col);
                let next = point(rings[(row + 1).min(rings.len() - 1)], col);
                (p, tangent.cross(next - previous).normalize_or_zero())
            };
            if pair[0].1 == 0.0 || pair[1].1 == 0.0 {
                let [a, b] = [point(pair[0], i), point(pair[1], i)];
                let triangle = if pair[0].1 == 0.0 {
                    [a, point(pair[1], i + 1), b]
                } else {
                    [a, point(pair[0], i + 1), b]
                };
                m.face(triangle, color, material);
            } else {
                let [a, b, c, d] = [
                    vertex(ring, i),
                    vertex(ring, i + 1),
                    vertex(ring + 1, i + 1),
                    vertex(ring + 1, i),
                ];
                for (p, normal) in [a, b, c, a, c, d] {
                    m.push(p, normal, color, material);
                }
            }
        }
    }
}

pub(in crate::scene) fn satellite(right: bool) -> Geometry {
    let mut m = Mesh::default();
    stand(&mut m);
    let axis = [vec2(-3.0, 64.0), vec2(-10.0, 75.7)];
    profile(
        &mut m,
        axis,
        &[
            (-57.0, 34.0),
            (-54.0, 46.0),
            (-45.0, 49.0),
            (-14.0, 57.0),
            (27.0, 69.0),
            (45.0, 72.5),
            (51.0, 73.0),
        ],
        SHELL,
        mat::SOLID,
    );
    profile(
        &mut m,
        axis,
        &[(51.0, 73.0), (55.0, 72.0), (57.5, 69.0)],
        EDGE,
        mat::SOLID,
    );
    profile(
        &mut m,
        axis,
        &[(57.5, 69.0), (58.0, 52.0), (58.7, 22.0), (59.0, 0.0)],
        CLOTH,
        mat::SPEAKER_CLOTH,
    );
    profile(
        &mut m,
        axis,
        &[(-58.6, 38.0), (-58.5, 43.0), (-54.0, 45.0)],
        EDGE,
        mat::SOLID,
    );
    profile(
        &mut m,
        axis,
        &[(-59.0, 0.0), (-58.9, 23.0), (-58.6, 38.0)],
        LENS,
        mat::SPEAKER_LED,
    );

    let lip = |i: usize, z: f32| {
        let t = i as f32 / 12.0;
        vec3(16.0 + t * 51.0, 3.8 + t * t * 10.0, z)
    };
    for i in 0..12 {
        let a = lip(i, 49.0);
        let b = lip(i + 1, 49.0);
        m.quad(
            [a, b, b + Vec3::Y * 2.0, a + Vec3::Y * 2.0],
            LENS,
            mat::SPEAKER_LED,
        );
        m.quad(
            [
                a + Vec3::Y * 2.0,
                b + Vec3::Y * 2.0,
                lip(i + 1, 36.0) + Vec3::Y * 2.0,
                lip(i, 36.0) + Vec3::Y * 2.0,
            ],
            LENS,
            mat::SPEAKER_LED,
        );
    }

    if right {
        for x in [-19.0, 0.0] {
            m.part([x, 136.5, 14.0], [12.0, 2.5, 8.0], 2.0, EDGE, mat::SOLID);
        }
        m.part(
            [-8.0, 144.3, 32.0],
            [8.0, 2.0, 7.5],
            2.0,
            RECESS,
            mat::SOLID,
        );
    }
    geometry(m, SATELLITE, right)
}

pub(in crate::scene) fn subwoofer() -> Geometry {
    let mut m = Mesh::default();
    m.part(
        [0.0, 213.0, -1.5],
        [SUBWOOFER.x, 382.0, 204.0],
        2.2,
        SHELL,
        mat::SOLID,
    );
    m.part(
        [0.0, 215.0, 101.0],
        [249.0, 374.0, 1.0],
        1.5,
        [37, 39, 41],
        mat::SOLID,
    );
    let port = [vec2(0.0, 326.0); 2];
    profile(
        &mut m,
        port,
        &[(101.4, 53.0), (103.5, 51.0), (103.1, 46.0)],
        EDGE,
        mat::SUBWOOFER_PORT,
    );
    profile(
        &mut m,
        port,
        &[(103.1, 46.0), (102.8, 37.0), (102.1, 31.0), (102.0, 0.0)],
        RECESS,
        mat::SUBWOOFER_PORT,
    );
    for x in [-100.0, 100.0] {
        for z in [-78.0, 78.0] {
            super::cylindrical_side(&mut m, vec3(x, 0.0, z), vec3(x, 23.0, z), 10.5, RECESS);
        }
    }
    geometry(m, SUBWOOFER, false)
}

fn geometry(mut m: Mesh, size: Vec3, mirror: bool) -> Geometry {
    for triangle in m.vertices.chunks_exact_mut(3) {
        if mirror {
            triangle.swap(1, 2);
        }
        for v in triangle {
            if mirror {
                v.point[0] = -v.point[0];
                v.normal[0] = -v.normal[0];
            }
            v.point = (Vec3::from_array(v.point) / MM_PER_UNIT).to_array();
        }
    }
    let half = size / (2.0 * MM_PER_UNIT);
    let center = Vec3::Y * half.y;
    Geometry {
        mesh: IndexedModel::new(&m.vertices, m.vertices.len(), center, half),
        atlas: Vec::new(),
        center,
        half,
        screen: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enclosures_use_the_published_dimensions_and_only_satellites_emit() {
        for (geometry, size, lit) in [
            (satellite(false), SATELLITE, true),
            (satellite(true), SATELLITE, true),
            (subwoofer(), SUBWOOFER, false),
        ] {
            let mesh = geometry.mesh;
            let mut low = Vec3::splat(f32::INFINITY);
            let mut high = Vec3::splat(f32::NEG_INFINITY);
            let mut front = false;
            let mut rear = false;
            for &i in &mesh.indices[mesh.body.start as usize..mesh.body.end as usize] {
                let v = mesh.vertices[i as usize];
                let p = Vec3::from_array(v.point) * MM_PER_UNIT;
                low = low.min(p);
                high = high.max(p);
                if v.material[3] == mat::SPEAKER_LED {
                    front |= p.z > 0.0;
                    rear |= p.z < 0.0;
                }
            }
            assert!(
                ((high - low) - size).abs().max_element() < 0.5,
                "{low:?} to {high:?}"
            );
            assert_eq!(low.y, 0.0);
            assert_eq!((front, rear), (lit, lit));
        }
    }
}
