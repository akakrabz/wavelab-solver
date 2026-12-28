//! Points and vectors in double precision, wavelengths.

pub type P3 = [f64; 3];

pub fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `p` moved by `k` times `d`.
pub fn step(p: P3, d: P3, k: f64) -> P3 {
    [p[0] + k * d[0], p[1] + k * d[1], p[2] + k * d[2]]
}

pub fn scale(a: P3, k: f64) -> P3 {
    a.map(|x| k * x)
}

pub fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}

/// Unit vector; zero stays zero.
pub fn unit(a: P3) -> P3 {
    let l = len(a);
    if l > 0.0 {
        a.map(|x| x / l)
    } else {
        a
    }
}

/// Part of `a` across the unit vector `n`.
pub fn across(a: P3, n: P3) -> P3 {
    step(a, n, -dot(a, n))
}

/// Distance from `p` to a segment.
pub fn segment_distance(p: P3, a: P3, b: P3) -> f64 {
    let (ab, ap) = (sub(b, a), sub(p, a));
    let t = (dot(ap, ab) / dot(ab, ab).max(1e-300)).clamp(0.0, 1.0);
    len(step(ap, ab, -t))
}

/// Is `p` in the box of ±`half`?
pub fn inside(p: P3, half: f64) -> bool {
    p.iter().all(|x| x.abs() <= half)
}

/// Distance from `p` along unit `d` to the wall of the box of ±`half`.
pub fn exit_distance(p: P3, d: P3, half: f64) -> f64 {
    let to_wall = |k: usize| (half * d[k].signum() - p[k]) / d[k];
    (0..3)
        .filter(|k| d[*k].abs() > 1e-12)
        .map(to_wall)
        .fold(f64::INFINITY, f64::min)
        .max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_to_segment() {
        let (a, b) = ([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]);
        assert!((segment_distance([0.5, 0.0, 0.3], a, b) - 0.5).abs() < 1e-12);
        assert!((segment_distance([0.0, 0.0, 3.0], a, b) - 2.0).abs() < 1e-12);
        assert!((segment_distance([0.0, 1.0, 0.0], a, a) - 1.0_f64.hypot(1.0)).abs() < 1e-12);
    }

    #[test]
    fn way_to_the_wall() {
        assert_eq!(exit_distance([0.0; 3], [1.0, 0.0, 0.0], 4.0), 4.0);
        assert_eq!(exit_distance([1.0, 3.0, 0.0], [0.0, -1.0, 0.0], 4.0), 7.0);
        let s = 0.5f64.sqrt();
        let d = exit_distance([3.0, 0.0, 0.0], [s, s, 0.0], 4.0);
        assert!((d - 2f64.sqrt()).abs() < 1e-12, "{d}");
    }
}
