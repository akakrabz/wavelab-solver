//! What the microphones hear from a direction, whoever knows it: solved, ideal or synthetic.

use crate::C64;
use parts::{add, dot, norm, scale, sub, V3};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// Knows the response of each microphone, as [`crate::Patterns`] defines it, towards any direction.
pub trait Hears: Send + Sync {
    fn places(&self) -> &[V3];
    fn frequencies(&self) -> &[f64];
    /// Speed of sound, m/s.
    fn c(&self) -> f64;
    /// `[direction][microphone]`, flat. `to` are unit vectors.
    fn hear(&self, frequency: usize, to: &[V3]) -> Result<Vec<C64>, String>;
    /// Nothing but the places and the speed of sound.
    fn is_ideal(&self) -> bool {
        false
    }
}

fn wavenumber(h: &(impl Hears + ?Sized), frequency: usize) -> Result<f64, String> {
    let f = h.frequencies().get(frequency);
    let f = f.ok_or("there is no such frequency in these patterns")?;
    Ok(2.0 * PI * f / h.c())
}

/// Microphones in open air with nothing around them: e^(jk d·x) for sound from d.
#[derive(Clone, Debug, PartialEq)]
pub struct Free {
    pub places: Vec<V3>,
    pub c: f64,
    pub frequencies: Vec<f64>,
}

impl Free {
    /// The same places, frequencies and speed of sound, without the bodies.
    pub fn of(h: &(impl Hears + ?Sized)) -> Self {
        Self {
            places: h.places().to_vec(),
            c: h.c(),
            frequencies: h.frequencies().to_vec(),
        }
    }

    /// `count` microphones along x around the origin.
    pub fn line(count: usize, pitch: f64, c: f64, frequency: f64) -> Self {
        let middle = (count as f64 - 1.0) / 2.0;
        Self {
            places: (0..count)
                .map(|i| [(i as f64 - middle) * pitch, 0.0, 0.0])
                .collect(),
            c,
            frequencies: vec![frequency],
        }
    }
}

impl Hears for Free {
    fn places(&self) -> &[V3] {
        &self.places
    }
    fn frequencies(&self) -> &[f64] {
        &self.frequencies
    }
    fn c(&self) -> f64 {
        self.c
    }
    fn hear(&self, frequency: usize, to: &[V3]) -> Result<Vec<C64>, String> {
        let k = wavenumber(self, frequency)?;
        let one = |d: &V3| {
            let d = *d;
            self.places
                .iter()
                .map(move |x| C64::from_polar(1.0, k * dot(d, *x)))
        };
        Ok(to.iter().flat_map(one).collect())
    }
    fn is_ideal(&self) -> bool {
        true
    }
}

/// Known towards a list of directions and nowhere else: what a sweep solves for.
#[derive(Clone, Debug)]
pub struct Listed {
    places: Vec<V3>,
    c: f64,
    frequencies: Vec<f64>,
    index: HashMap<[u64; 3], usize>,
    /// Directions per frequency; more than `index` holds if some were given twice.
    count: usize,
    /// `[frequency][direction][microphone]`, flat.
    response: Vec<C64>,
}

fn key(d: V3) -> [u64; 3] {
    d.map(|v| (v + 0.0).to_bits())
}

impl Listed {
    /// `response` is `[frequency][direction][microphone]`, flat.
    pub fn new(
        places: Vec<V3>,
        c: f64,
        frequencies: Vec<f64>,
        to: &[V3],
        response: Vec<C64>,
    ) -> Result<Self, String> {
        let expected = places.len() * frequencies.len() * to.len();
        if response.len() != expected {
            return Err(format!("{} values, expected {expected}", response.len()));
        }
        Ok(Self {
            places,
            c,
            frequencies,
            index: to.iter().enumerate().map(|(i, d)| (key(*d), i)).collect(),
            count: to.len(),
            response,
        })
    }

    /// The same microphones with gain and phase errors, one complex factor each.
    pub fn with_gains(mut self, gains: &[C64]) -> Self {
        for (i, v) in self.response.iter_mut().enumerate() {
            *v *= gains[i % self.places.len()];
        }
        self
    }
}

impl Hears for Listed {
    fn places(&self) -> &[V3] {
        &self.places
    }
    fn frequencies(&self) -> &[f64] {
        &self.frequencies
    }
    fn c(&self) -> f64 {
        self.c
    }
    fn hear(&self, frequency: usize, to: &[V3]) -> Result<Vec<C64>, String> {
        wavenumber(self, frequency)?;
        let mics = self.places.len();
        let mut out = Vec::with_capacity(to.len() * mics);
        for d in to {
            let i = self.index.get(&key(*d)).ok_or_else(|| {
                format!("the direction {d:?} was not solved for; solve it with the others")
            })?;
            let start = (frequency * self.count + i) * mics;
            out.extend_from_slice(&self.response[start..start + mics]);
        }
        Ok(out)
    }
}

/// A body with a known answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Body {
    /// An endless flat wall through `at`: a microphone also hears what its mirror image would,
    /// times `strength`.
    Mirror { at: V3, normal: V3, strength: f64 },
    /// A small body that sends out `size`/r of the pressure that arrives at it.
    Dot { at: V3, size: f64 },
}

/// Free air plus bodies whose sound is known exactly; no body hears another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Bodies {
    pub free: Free,
    pub bodies: Vec<Body>,
}

impl Hears for Bodies {
    fn places(&self) -> &[V3] {
        &self.free.places
    }
    fn frequencies(&self) -> &[f64] {
        &self.free.frequencies
    }
    fn c(&self) -> f64 {
        self.free.c
    }
    fn hear(&self, frequency: usize, to: &[V3]) -> Result<Vec<C64>, String> {
        let k = wavenumber(self, frequency)?;
        let mut out = self.free.hear(frequency, to)?;
        for (d, row) in to.iter().zip(out.chunks_mut(self.free.places.len())) {
            for (x, v) in self.free.places.iter().zip(row) {
                for b in &self.bodies {
                    *v += match *b {
                        Body::Mirror {
                            at,
                            normal,
                            strength,
                        } => {
                            let n = scale(normal, 1.0 / norm(normal));
                            let image = add(*x, scale(n, -2.0 * dot(sub(*x, at), n)));
                            C64::from_polar(strength, k * dot(*d, image))
                        }
                        Body::Dot { at, size } => {
                            let r = norm(sub(*x, at)).max(1e-9);
                            C64::from_polar(size / r, k * (dot(*d, at) - r))
                        }
                    };
                }
            }
        }
        Ok(out)
    }
}

impl<T: Hears + ?Sized> Hears for Arc<T> {
    fn places(&self) -> &[V3] {
        (**self).places()
    }
    fn frequencies(&self) -> &[f64] {
        (**self).frequencies()
    }
    fn c(&self) -> f64 {
        (**self).c()
    }
    fn hear(&self, frequency: usize, to: &[V3]) -> Result<Vec<C64>, String> {
        (**self).hear(frequency, to)
    }
    fn is_ideal(&self) -> bool {
        (**self).is_ideal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_with_a_direction_twice_keeps_its_order() {
        let free = Free {
            frequencies: vec![30e3, 40e3],
            ..Free::line(3, 4e-3, 343.2, 40e3)
        };
        let (up, side) = ([0.0, 0.0, 1.0], [0.6, 0.0, 0.8]);
        let to = [up, side, up, [0.8, 0.0, 0.6]];
        let mut all = free.hear(0, &to).unwrap();
        all.extend(free.hear(1, &to).unwrap());
        let c = free.c;
        let list = Listed::new(free.places.clone(), c, free.frequencies.clone(), &to, all).unwrap();
        for f in 0..2 {
            assert_eq!(list.hear(f, &[side, up]), free.hear(f, &[side, up]));
        }
        assert!(list
            .hear(0, &[[1.0, 0.0, 0.0]])
            .unwrap_err()
            .contains("not solved"));
        assert!(list.hear(2, &[up]).is_err());
    }
}
