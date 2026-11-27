//! An arm reaching for a hand pose (two-bone IK), for Kratos's own moves in play: his body keeps his moves while each
//! hand goes where the game's animation holds the weapon (gowring.dll `moves`; until 0.1.103 the weapon floated where
//! the game's hand was while his hand was elsewhere).
//!
//! Poses are model-space world transforms per bone, row-major 4x4 with the translation in the last column (as
//! gowring.dll's `bonepose`). The upper arm turns about the shoulder and the forearm about the elbow, each carrying
//! every bone under it; the elbow bends in the plane it already bends in; the hand then takes the target's turn.

pub type M = [[f64; 4]; 4];
type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> Option<V> {
    let l = len(a);
    (l > 1e-9).then(|| a.map(|x| x / l))
}
fn pos(m: &M) -> V {
    [m[0][3], m[1][3], m[2][3]]
}

pub fn mul(a: &M, b: &M) -> M {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// A turn by `angle` about the unit `axis` through `pivot`.
fn turn_about(axis: V, angle: f64, pivot: V) -> M {
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    let [x, y, z] = axis;
    let r = [[t * x * x + c, t * x * y - s * z, t * x * z + s * y], [t * x * y + s * z, t * y * y + c, t * y * z - s * x], [t * x * z - s * y, t * y * z + s * x, t * z * z + c]];
    let mut m = [[0.0; 4]; 4];
    for i in 0..3 {
        m[i][..3].copy_from_slice(&r[i]);
        m[i][3] = pivot[i] - (0..3).map(|k| r[i][k] * pivot[k]).sum::<f64>();
    }
    m[3][3] = 1.0;
    m
}

/// The turn taking direction `from` onto `to` (both non-zero) about `pivot`.
fn swing(from: V, to: V, pivot: V) -> Option<M> {
    let (f, t) = (unit(from)?, unit(to)?);
    let c = dot(f, t).clamp(-1.0, 1.0);
    let axis = match unit(cross(f, t)) {
        Some(a) => a,
        None if c > 0.0 => return None,
        // opposite: any axis across `f`
        None => unit(cross(f, [1.0, 0.0, 0.0])).or_else(|| unit(cross(f, [0.0, 1.0, 0.0])))?,
    };
    Some(turn_about(axis, c.acos(), pivot))
}

fn apply(world: &mut [M], bones: &[usize], m: &M) {
    for b in bones {
        world[*b] = mul(m, &world[*b]);
    }
}

/// Rotation part of `m` (orthonormalised) as a quaternion (x, y, z, w).
fn quat(m: &M) -> [f64; 4] {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    };
    let l = q.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
    q.map(|x| x / l)
}

fn rot(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)], [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)], [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)]]
}

/// Scale of each column (the bone's own axes), to keep it while the rotation is replaced.
fn scales(m: &M) -> V {
    std::array::from_fn(|c| (0..3).map(|r| m[r][c] * m[r][c]).sum::<f64>().sqrt())
}

/// An arm: its upper arm, forearm and hand, and every bone under each (each list holds the bone itself; the upper
/// arm's holds the forearm's, the forearm's the hand's).
pub struct Arm<'a> {
    pub upper: usize,
    pub fore: usize,
    pub hand: usize,
    pub under_upper: &'a [usize],
    pub under_fore: &'a [usize],
    pub under_hand: &'a [usize],
}

/// Move `arm` in `world` so its hand takes `target` (position and turn), `weight` of the way (0 leaves it, 1 all the
/// way). Out of reach, the arm points straight at it. Returns how far the hand ends from the target (m), 0 when it
/// reaches it.
pub fn reach(world: &mut [M], arm: &Arm, target: &M, weight: f64) -> f64 {
    let w = weight.clamp(0.0, 1.0);
    if w <= 0.0 {
        return len(sub(pos(&world[arm.hand]), pos(target)));
    }
    let (s, e0, h0) = (pos(&world[arm.upper]), pos(&world[arm.fore]), pos(&world[arm.hand]));
    // where the hand goes: `w` of the way from where it is
    let goal: V = std::array::from_fn(|k| h0[k] + w * (pos(target)[k] - h0[k]));
    let (a, b) = (len(sub(e0, s)), len(sub(h0, e0)));
    if a < 1e-6 || b < 1e-6 {
        return len(sub(h0, pos(target)));
    }
    let d = len(sub(goal, s)).clamp((a - b).abs() + 1e-6, a + b - 1e-6);
    // 1. bend the elbow to the length wanted, in the plane it bends in (straight: about a sideways axis)
    let bend = unit(cross(sub(e0, s), sub(h0, e0))).or_else(|| unit(cross(sub(e0, s), [0.0, 0.0, 1.0]))).or_else(|| unit(cross(sub(e0, s), [1.0, 0.0, 0.0])));
    if let Some(n) = bend {
        let inner = |c: f64| ((a * a + b * b - c * c) / (2.0 * a * b)).clamp(-1.0, 1.0).acos();
        let delta = inner(len(sub(h0, s))) - inner(d);
        // the turn that opens the elbow by `delta`: whichever sign brings the hand to `d` from the shoulder
        let best = [delta, -delta].into_iter().map(|ang| turn_about(n, ang, e0)).min_by(|x, y| {
            let at = |m: &M| (len(sub(pos(&mul(m, &world[arm.hand])), s)) - d).abs();
            at(x).total_cmp(&at(y))
        });
        if let Some(m) = best {
            apply(world, arm.under_fore, &m);
        }
    }
    // 2. the whole arm about the shoulder, the hand onto the goal's direction
    if let Some(m) = swing(sub(pos(&world[arm.hand]), s), sub(goal, s), s) {
        apply(world, arm.under_upper, &m);
    }
    // 3. the hand (and what it holds) turned `w` of the way to the target's turn, about its joint
    let (q0, mut q1) = (quat(&world[arm.hand]), quat(target));
    if q0.iter().zip(&q1).map(|(x, y)| x * y).sum::<f64>() < 0.0 {
        q1 = q1.map(|x| -x);
    }
    let q: [f64; 4] = std::array::from_fn(|k| q0[k] + w * (q1[k] - q0[k]));
    let l = q.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
    let r = rot(q.map(|x| x / l));
    let sc = scales(&world[arm.hand]);
    let mut want = world[arm.hand];
    for i in 0..3 {
        for c in 0..3 {
            want[i][c] = r[i][c] * sc[c];
        }
    }
    // the change that takes the hand from where it is to `want`, applied to the hand and all under it
    if let Some(inv) = invert(&world[arm.hand]) {
        let m = mul(&want, &inv);
        apply(world, arm.under_hand, &m);
    }
    len(sub(pos(&world[arm.hand]), pos(target)))
}

/// Inverse of an affine 4x4.
pub fn invert(m: &M) -> Option<M> {
    let a = |r: usize, c: usize| m[r][c];
    let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1)) - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0)) + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0));
    if det.abs() < 1e-12 {
        return None;
    }
    let mut r = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            let (i1, i2, j1, j2) = ((j + 1) % 3, (j + 2) % 3, (i + 1) % 3, (i + 2) % 3);
            r[i][j] = (a(i1, j1) * a(i2, j2) - a(i1, j2) * a(i2, j1)) / det;
        }
    }
    for i in 0..3 {
        r[i][3] = -(0..3).map(|k| r[i][k] * m[k][3]).sum::<f64>();
    }
    r[3][3] = 1.0;
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: V) -> M {
        [[1.0, 0.0, 0.0, p[0]], [0.0, 1.0, 0.0, p[1]], [0.0, 0.0, 1.0, p[2]], [0.0, 0.0, 0.0, 1.0]]
    }

    /// shoulder, elbow, hand, a finger: an arm out along +x, bent a little at the elbow
    fn arm_pose() -> Vec<M> {
        vec![at([0.2, 1.4, 0.0]), at([0.48, 1.4, -0.03]), at([0.71, 1.4, 0.0]), at([0.8, 1.4, 0.0])]
    }

    fn arm() -> Arm<'static> {
        Arm { upper: 0, fore: 1, hand: 2, under_upper: &[0, 1, 2, 3], under_fore: &[1, 2, 3], under_hand: &[2, 3] }
    }

    #[test]
    fn the_hand_reaches_the_target_and_the_bones_keep_their_lengths() {
        let mut w = arm_pose();
        let (a, b, f) = (len(sub(pos(&w[1]), pos(&w[0]))), len(sub(pos(&w[2]), pos(&w[1]))), len(sub(pos(&w[3]), pos(&w[2]))));
        // in front of the chest, turned 90 degrees about y
        let mut target = turn_about([0.0, 1.0, 0.0], std::f64::consts::FRAC_PI_2, [0.0; 3]);
        target[0][3] = 0.05;
        target[1][3] = 1.15;
        target[2][3] = -0.3;
        let miss = reach(&mut w, &arm(), &target, 1.0);
        assert!(miss < 1e-6, "missed by {miss}");
        assert!((len(sub(pos(&w[0]), [0.2, 1.4, 0.0]))).abs() < 1e-9, "the shoulder moved");
        assert!((len(sub(pos(&w[1]), pos(&w[0]))) - a).abs() < 1e-9);
        assert!((len(sub(pos(&w[2]), pos(&w[1]))) - b).abs() < 1e-9);
        assert!((len(sub(pos(&w[3]), pos(&w[2]))) - f).abs() < 1e-9);
        // the hand has the target's turn
        for r in 0..3 {
            for c in 0..3 {
                assert!((w[2][r][c] - target[r][c]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn out_of_reach_the_arm_points_at_the_target() {
        let mut w = arm_pose();
        let target = at([-1.0, 1.4, 0.0]);
        let miss = reach(&mut w, &arm(), &target, 1.0);
        assert!(miss > 0.5);
        let dir = unit(sub(pos(&w[2]), pos(&w[0]))).unwrap();
        assert!(dot(dir, [-1.0, 0.0, 0.0]) > 0.999);
    }

    #[test]
    fn weight_zero_leaves_the_arm_and_half_goes_partway() {
        let mut w = arm_pose();
        let before = w.clone();
        let target = at([0.3, 1.0, -0.3]);
        reach(&mut w, &arm(), &target, 0.0);
        assert_eq!(w, before);
        let start = len(sub(pos(&before[2]), pos(&target)));
        let miss = reach(&mut w, &arm(), &target, 0.5);
        assert!((miss - start / 2.0).abs() < 1e-6, "{miss} vs {start}");
    }

    #[test]
    fn invert_undoes_a_turn_and_a_move() {
        let mut m = turn_about(unit([0.3, 1.0, -0.2]).unwrap(), 0.7, [0.1, 0.5, 0.2]);
        m[0][3] += 0.4;
        let i = invert(&m).unwrap();
        let p = mul(&i, &m);
        for r in 0..4 {
            for c in 0..4 {
                assert!((p[r][c] - if r == c { 1.0 } else { 0.0 }).abs() < 1e-9);
            }
        }
    }
}
