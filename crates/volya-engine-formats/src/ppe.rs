// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Post-process effect files, `.ppe` (docs/formats/ppe-format.md; section
//! numbers are its): the layout (2), the lengths (3), a curve evaluated at
//! a time (4) and the effect's values before its factor weights them
//! (5 steps 1 – 3), in single precision.
//!
//! What the spec leaves unestablished is an [`Unestablished`] error naming
//! the case, never a guess (TODO(#1818)): a file shorter than its layout,
//! key times that do not strictly increase, behaviours and shapes above 5,
//! an oscillation mirrored outside the keys, a Bézier search that never
//! comes within 0.0001, a wrapped time outside the keys, and the disputed
//! wrap quotient of behaviours 3 and 4 where its two readings differ.

use std::cmp::Ordering;
use std::fmt;

/// A case the spec leaves unestablished (TODO(#1818)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unestablished(pub &'static str);

impl fmt::Display for Unestablished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is unestablished (#1818)", self.0)
    }
}

impl std::error::Error for Unestablished {}

/// One key (2.4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Key {
    pub value: f32,
    /// Seconds.
    pub time: f32,
    /// 0 … 5 (4.4).
    pub shape: u8,
    /// *T*, *C*, *B* (4.5).
    pub tension: f32,
    pub continuity: f32,
    pub bias: f32,
    /// *h1* … *h4* (4.5, 4.6).
    pub h: [f32; 4],
}

impl Key {
    fn h1(&self) -> f32 {
        self.h[0]
    }
    fn h2(&self) -> f32 {
        self.h[1]
    }
    fn h3(&self) -> f32 {
        self.h[2]
    }
    fn h4(&self) -> f32 {
        self.h[3]
    }
}

/// One value curve (2.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// Behaviour before the first key and after the last (4.2).
    pub before: u8,
    pub after: u8,
    /// In file order, times strictly increasing.
    pub keys: Vec<Key>,
}

impl Default for Curve {
    /// A curve never read: no keys, behaviours 1 and 1 (2.3).
    fn default() -> Self {
        Curve {
            before: 1,
            after: 1,
            keys: Vec::new(),
        }
    }
}

/// A colour parameter (2.2): its leading real (unused) and its red, green
/// and blue curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colour {
    pub leading: f32,
    pub curves: [Curve; 3],
}

impl Colour {
    fn length(&self) -> f32 {
        (self.curves.iter()).fold(0.0, |l, c| f32::max(l, c.length()))
    }

    fn at(&self, t: f32) -> Result<[f32; 3], Unestablished> {
        Ok([
            self.curves[0].at(t)?,
            self.curves[1].at(t)?,
            self.curves[2].at(t)?,
        ])
    }
}

/// An effect file's ten parameters (2.1), named after the values they set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostProcessEffect {
    pub color_base: Colour,
    pub color_add: Colour,
    pub color_gray: Colour,
    pub gray: Curve,
    pub blur: Curve,
    pub dual_h: Curve,
    pub dual_v: Curve,
    pub noise_intensity: Curve,
    pub noise_grain: Curve,
    pub noise_fps: Curve,
}

/// The effect's values at a time (5 steps 1 – 3), before the factor: the
/// colours offset by the identity's, the noise the identity's where its
/// curve has no keys and fps × 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Values {
    pub blur: f32,
    pub gray: f32,
    pub dual: [f32; 2],
    /// Intensity, grain, fps.
    pub noise: [f32; 3],
    pub color_base: [f32; 3],
    pub color_gray: [f32; 3],
    pub color_add: [f32; 3],
}

/// The identity's colours (5 step 2; frame-presentation.md 2.1).
pub const IDENTITY_COLOR_BASE: f32 = 0.5;
pub const IDENTITY_COLOR_GRAY: f32 = 0.333;
pub const IDENTITY_COLOR_ADD: f32 = 0.0;
/// The identity's noise: intensity, grain, fps (5 step 3).
pub const IDENTITY_NOISE: [f32; 3] = [0.0, 1.0, 30.0];

/// The factor of a keyed noise.fps curve's value (5 step 3).
const FPS_SCALE: f32 = 100.0;

/// The quantised real's range (2.4).
const QUANTISED_LO: f32 = -32.0;
const QUANTISED_HI: f32 = 32.0;

/// The Bézier search's tolerance (4.6).
const BEZIER_TOLERANCE: f32 = 0.0001;

/// ρ's threshold and factor (4.2).
const RHO_THRESHOLD: f32 = 0.00001;
const RHO_FACTOR: f32 = 100000.0;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Unestablished> {
        let end = self.at + N;
        // TODO(#1818): the reads are not checked against the file's end
        // (2.1); what a shorter file does is unestablished.
        let b = (self.bytes.get(self.at..end))
            .ok_or(Unestablished("a file shorter than its layout"))?;
        self.at = end;
        Ok(b.try_into().expect("N bytes"))
    }

    fn u8(&mut self) -> Result<u8, Unestablished> {
        Ok(self.take::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, Unestablished> {
        Ok(u16::from_le_bytes(self.take()?))
    }

    fn real(&mut self) -> Result<f32, Unestablished> {
        Ok(f32::from_le_bytes(self.take()?))
    }

    /// *lo* + *w* · (*hi* − *lo*) · (1/65535), single precision (2.4).
    fn quantised(&mut self) -> Result<f32, Unestablished> {
        let w = f32::from(self.u16()?);
        Ok(QUANTISED_LO + w * (QUANTISED_HI - QUANTISED_LO) * (1.0 / 65535.0))
    }

    fn key(&mut self) -> Result<Key, Unestablished> {
        let mut key = Key {
            value: self.real()?,
            time: self.real()?,
            shape: self.u8()?,
            ..Key::default()
        };
        // Shape 4 has no reals: all 0 (2.4).
        if key.shape != 4 {
            key.tension = self.quantised()?;
            key.continuity = self.quantised()?;
            key.bias = self.quantised()?;
            for h in &mut key.h {
                *h = self.quantised()?;
            }
        }
        Ok(key)
    }

    fn curve(&mut self) -> Result<Curve, Unestablished> {
        let before = self.u8()?;
        let after = self.u8()?;
        let n = self.u16()?;
        let keys = (0..n).map(|_| self.key()).collect::<Result<Vec<_>, _>>()?;
        // TODO(#1818): the evaluation assumes increasing times (2.3); what
        // it does with others is unestablished (section 7).
        let increasing = |w: &[Key]| w[0].time.partial_cmp(&w[1].time) == Some(Ordering::Less);
        if !keys.windows(2).all(increasing) {
            return Err(Unestablished("key times that do not strictly increase"));
        }
        Ok(Curve {
            before,
            after,
            keys,
        })
    }

    fn colour(&mut self) -> Result<Colour, Unestablished> {
        Ok(Colour {
            leading: self.real()?,
            curves: [self.curve()?, self.curve()?, self.curve()?],
        })
    }
}

impl PostProcessEffect {
    /// Reads a file (2.1): a word, then the ten parameters in order; bytes
    /// after the tenth are not read.
    pub fn parse(bytes: &[u8]) -> Result<Self, Unestablished> {
        let mut r = Reader { bytes, at: 0 };
        r.take::<4>()?;
        Ok(PostProcessEffect {
            color_base: r.colour()?,
            color_add: r.colour()?,
            color_gray: r.colour()?,
            gray: r.curve()?,
            blur: r.curve()?,
            dual_h: r.curve()?,
            dual_v: r.curve()?,
            noise_intensity: r.curve()?,
            noise_grain: r.curve()?,
            noise_fps: r.curve()?,
        })
    }

    /// The effect's length *L* (3): the greatest of its parameters'
    /// lengths, at least 0.
    pub fn length(&self) -> f32 {
        let colours = [&self.color_base, &self.color_add, &self.color_gray];
        let singles = [
            &self.gray,
            &self.blur,
            &self.dual_h,
            &self.dual_v,
            &self.noise_intensity,
            &self.noise_grain,
            &self.noise_fps,
        ];
        let l = colours.iter().fold(0.0, |l, c| f32::max(l, c.length()));
        singles.iter().fold(l, |l, c| f32::max(l, c.length()))
    }

    /// The effect's values at local time `t` (5 steps 1 – 3).
    pub fn values(&self, t: f32) -> Result<Values, Unestablished> {
        let offset = |c: [f32; 3], identity: f32| c.map(|v| v + identity);
        let noise = |c: &Curve, identity: f32, scale: f32| -> Result<f32, Unestablished> {
            // The test is on the key count, not the value.
            if c.keys.is_empty() {
                Ok(identity)
            } else {
                Ok(c.at(t)? * scale)
            }
        };
        Ok(Values {
            blur: self.blur.at(t)?,
            gray: self.gray.at(t)?,
            dual: [self.dual_h.at(t)?, self.dual_v.at(t)?],
            noise: [
                noise(&self.noise_intensity, IDENTITY_NOISE[0], 1.0)?,
                noise(&self.noise_grain, IDENTITY_NOISE[1], 1.0)?,
                noise(&self.noise_fps, IDENTITY_NOISE[2], FPS_SCALE)?,
            ],
            color_base: offset(self.color_base.at(t)?, IDENTITY_COLOR_BASE),
            color_gray: offset(self.color_gray.at(t)?, IDENTITY_COLOR_GRAY),
            color_add: offset(self.color_add.at(t)?, IDENTITY_COLOR_ADD),
        })
    }
}

/// ρ(*a*, *b*) (4.2).
fn rho(a: f32, b: f32) -> f32 {
    if b.abs() > RHO_THRESHOLD {
        a / b
    } else {
        a * RHO_FACTOR
    }
}

fn above_five() -> Unestablished {
    // TODO(#1818): review gap 1, not in the spec's body.
    Unestablished("a behaviour or shape above 5")
}

impl Curve {
    /// The curve's length (3): its last key's time minus its first's; 0
    /// without keys.
    pub fn length(&self) -> f32 {
        match (self.keys.first(), self.keys.last()) {
            (Some(f), Some(l)) => l.time - f.time,
            _ => 0.0,
        }
    }

    /// The curve's value at time `t` (4).
    pub fn at(&self, t: f32) -> Result<f32, Unestablished> {
        let keys = &self.keys;
        let (first, last) = match keys.as_slice() {
            [] => return Ok(0.0),
            [only] => return Ok(only.value),
            [first, .., last] => (first, last),
        };
        let lambda = last.time - first.time;
        let mut t = t;
        let mut offset = 0.0;
        if t < first.time || t > last.time {
            let before = t < first.time;
            let behaviour = if before { self.before } else { self.after };
            match behaviour {
                0 => return Ok(0.0),
                1 => return Ok(if before { first.value } else { last.value }),
                2 => t = self.wrap(t, false)?.0,
                3 => {
                    let (wrapped, i) = self.wrap(t, true)?;
                    t = if i % 2 != 0 {
                        lambda - wrapped
                    } else {
                        wrapped
                    };
                    if t < first.time || t > last.time {
                        // TODO(#1818): section 7.
                        return Err(Unestablished("an oscillation mirrored outside the keys"));
                    }
                }
                4 => {
                    let (wrapped, i) = self.wrap(t, true)?;
                    t = wrapped;
                    offset = i as f32 * (last.value - first.value);
                }
                5 => {
                    return Ok(if before {
                        first.value + self.first_slope()? * (t - first.time)
                    } else {
                        last.value + self.last_slope()? * (t - last.time)
                    });
                }
                _ => return Err(above_five()),
            }
        }
        Ok(self.inside(t)? + offset)
    }

    /// *t*′ and the cycle index *i* of 4.3. `index`: behaviours 3 and 4.
    fn wrap(&self, t: f32, index: bool) -> Result<(f32, i32), Unestablished> {
        let (tf, tl) = (self.keys[0].time, self.keys[self.keys.len() - 1].time);
        let lambda = tl - tf;
        if lambda == 0.0 {
            return Ok((tf, 0));
        }
        let q = (t / lambda).floor();
        // TODO(#1818): disputed in review: for behaviours 3 and 4 the
        // quotient may be t · r with r = 1/Λ in single precision; where the
        // two readings differ, neither is established.
        let r = 1.0 / lambda;
        if index && (t * r).floor() != q {
            return Err(Unestablished(
                "the wrap quotient at a multiple of the length",
            ));
        }
        let wrapped = tf + t - lambda * q;
        let delta = if wrapped > t { 0.5 } else { -0.5 };
        let i = -((wrapped - t) / lambda + delta).trunc();
        if index && -((wrapped - t) * r + delta).trunc() != i {
            return Err(Unestablished("the cycle index at a multiple of the length"));
        }
        Ok((wrapped, i as i32))
    }

    /// The slope *s*_f of behaviour 5 before the keys (4.2).
    fn first_slope(&self) -> Result<f32, Unestablished> {
        let (f, k1) = (&self.keys[0], &self.keys[1]);
        let span = k1.time - f.time;
        Ok(match f.shape {
            0 => {
                (1.0 - f.bias) * (1.0 - f.continuity) * (1.0 - f.tension) * (k1.value - f.value)
                    / span
            }
            1 | 2 => f.h2() / span,
            3 => (k1.value - f.value) / span,
            4 => 0.0,
            5 => rho(f.h4(), f.h3()),
            _ => return Err(above_five()),
        })
    }

    /// The slope *s*_l of behaviour 5 after the keys (4.2).
    fn last_slope(&self) -> Result<f32, Unestablished> {
        let n = self.keys.len();
        let (p, l) = (&self.keys[n - 2], &self.keys[n - 1]);
        let span = l.time - p.time;
        Ok(match l.shape {
            0 => {
                (1.0 - l.continuity) * (1.0 - l.tension) * (1.0 + l.bias) * (l.value - p.value)
                    / span
            }
            1 | 2 => l.h1() / span,
            3 => (l.value - p.value) / span,
            4 => 0.0,
            5 => rho(l.h2(), l.h1()),
            _ => return Err(above_five()),
        })
    }

    /// The value inside the keys (4.4).
    fn inside(&self, t: f32) -> Result<f32, Unestablished> {
        let keys = &self.keys;
        let Some(j) = (0..keys.len() - 1).find(|&j| t <= keys[j + 1].time) else {
            // TODO(#1818): a wrapped time rounded past the last key.
            return Err(Unestablished("a wrapped time outside the keys"));
        };
        if t < keys[0].time {
            return Err(Unestablished("a wrapped time outside the keys"));
        }
        let (a, b) = (&keys[j], &keys[j + 1]);
        if t == a.time {
            return Ok(a.value);
        }
        if t == b.time {
            return Ok(b.value);
        }
        let u = (t - a.time) / (b.time - a.time);
        match b.shape {
            0..=2 => {
                let (u2, u3) = (u * u, u * u * u);
                let h2 = 3.0 * u2 - 2.0 * u3;
                let h3 = u3 - 2.0 * u2 + u;
                let h4 = u3 - u2;
                let out = self.outgoing(j)?;
                let inc = self.incoming(j)?;
                Ok((1.0 - h2) * a.value + h2 * b.value + h3 * out + h4 * inc)
            }
            3 => Ok(a.value + (b.value - a.value) * u),
            4 => Ok(a.value),
            5 => self.bezier(j, t),
            _ => Err(above_five()),
        }
    }

    /// out(*k*_a) of the segment *j*, *j* + 1 (4.5).
    fn outgoing(&self, j: usize) -> Result<f32, Unestablished> {
        let (a, b) = (&self.keys[j], &self.keys[j + 1]);
        let p = j.checked_sub(1).map(|i| &self.keys[i]);
        let scale = |p: &Key| (b.time - a.time) / (b.time - p.time);
        Ok(match a.shape {
            0 => {
                let alpha = (1.0 - a.tension) * (1.0 + a.continuity) * (1.0 + a.bias);
                let beta = (1.0 - a.tension) * (1.0 - a.continuity) * (1.0 - a.bias);
                match p {
                    None => beta * (b.value - a.value),
                    Some(p) => {
                        (alpha * (a.value - p.value) + beta * (b.value - a.value)) * scale(p)
                    }
                }
            }
            1 | 2 => match p {
                None => a.h2(),
                Some(p) => a.h2() * scale(p),
            },
            3 => match p {
                None => b.value - a.value,
                Some(p) => ((a.value - p.value) + (b.value - a.value)) * scale(p),
            },
            4 => 0.0,
            5 => (b.time - a.time) * rho(a.h4(), a.h3()),
            _ => return Err(above_five()),
        })
    }

    /// in(*k*_b) of the segment *j*, *j* + 1 (4.5).
    fn incoming(&self, j: usize) -> Result<f32, Unestablished> {
        let (a, b) = (&self.keys[j], &self.keys[j + 1]);
        let q = self.keys.get(j + 2);
        let scale = |q: &Key| (b.time - a.time) / (q.time - a.time);
        Ok(match b.shape {
            0 => {
                let alpha = (1.0 - b.tension) * (1.0 - b.continuity) * (1.0 + b.bias);
                let beta = (1.0 - b.tension) * (1.0 + b.continuity) * (1.0 - b.bias);
                match q {
                    None => alpha * (b.value - a.value),
                    Some(q) => {
                        (alpha * (b.value - a.value) + beta * (q.value - b.value)) * scale(q)
                    }
                }
            }
            1 | 2 => match q {
                None => b.h1(),
                Some(q) => b.h1() * scale(q),
            },
            3 => match q {
                None => b.value - a.value,
                Some(q) => ((b.value - a.value) + (q.value - b.value)) * scale(q),
            },
            4 => 0.0,
            5 => (b.time - a.time) * rho(b.h2(), b.h1()),
            _ => return Err(above_five()),
        })
    }

    /// The Bézier segment *j*, *j* + 1 at `t` (4.6).
    fn bezier(&self, j: usize, t: f32) -> Result<f32, Unestablished> {
        let (a, b) = (&self.keys[j], &self.keys[j + 1]);
        let p0 = (a.time, a.value);
        let p1 = if a.shape == 5 {
            (a.time + a.h3(), a.value + a.h4())
        } else {
            (a.time + (b.time - a.time) / 3.0, a.value + a.h2() / 3.0)
        };
        let p2 = (b.time + b.h1(), b.value + b.h2());
        let p3 = (b.time, b.value);
        let cubic = |x0: f32, x1: f32, x2: f32, x3: f32| {
            let c = 3.0 * (x1 - x0);
            let b = 3.0 * (x2 - x1) - c;
            let a = (x3 - x0) - c - b;
            move |u: f32| a * u * u * u + b * u * u + c * u + x0
        };
        let time = cubic(p0.0, p1.0, p2.0, p3.0);
        let value = cubic(p0.1, p1.1, p2.1, p3.1);
        let (mut lo, mut hi, mut u) = (0.0f32, 1.0f32, 0.5f32);
        while (t - time(u)).abs() > BEZIER_TOLERANCE {
            if time(u) > t {
                hi = u;
            } else {
                lo = u;
            }
            let next = (lo + hi) / 2.0;
            if next == u {
                // TODO(#1818): believed not to end (section 7).
                return Err(Unestablished(
                    "a Bézier search that never comes within 0.0001",
                ));
            }
            u = next;
        }
        Ok(value(u))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of `shape`, its reals 0.
    fn key(time: f32, value: f32, shape: u8) -> Key {
        Key {
            time,
            value,
            shape,
            ..Key::default()
        }
    }

    fn curve(before: u8, after: u8, keys: &[(f32, f32)], shape: u8) -> Curve {
        Curve {
            before,
            after,
            keys: keys.iter().map(|&(t, v)| key(t, v, shape)).collect(),
        }
    }

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    /// The bytes of a curve as 2.3 lays it out; each key's seven reals are
    /// the word `w` (unless shape 4).
    fn curve_bytes(before: u8, after: u8, keys: &[(f32, f32, u8)], w: u16) -> Vec<u8> {
        let mut out = vec![before, after];
        out.extend_from_slice(&(keys.len() as u16).to_le_bytes());
        for &(t, v, shape) in keys {
            out.extend_from_slice(&v.to_le_bytes());
            out.extend_from_slice(&t.to_le_bytes());
            out.push(shape);
            if shape != 4 {
                for _ in 0..7 {
                    out.extend_from_slice(&w.to_le_bytes());
                }
            }
        }
        out
    }

    /// A file whose color_base red is `red` and every other curve empty.
    fn file_with_red(red: Vec<u8>) -> Vec<u8> {
        let empty = curve_bytes(1, 1, &[], 0);
        let mut out = 1u32.to_le_bytes().to_vec();
        out.extend_from_slice(&0x7Cu32.to_le_bytes());
        out.extend(red);
        out.extend(empty.clone());
        out.extend(empty.clone());
        for _ in 0..2 {
            out.extend_from_slice(&0u32.to_le_bytes());
            for _ in 0..3 {
                out.extend(empty.clone());
            }
        }
        for _ in 0..7 {
            out.extend(empty.clone());
        }
        out
    }

    #[test]
    fn quantised_reals_decode_as_2_4_states() {
        let mut bytes = Vec::new();
        for w in [32768u16, 31744, 33791, 0, 65535] {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let mut r = Reader {
            bytes: &bytes,
            at: 0,
        };
        let v: Vec<f32> = (0..5).map(|_| r.quantised().unwrap()).collect();
        assert!(close(v[0], 0.000488, 0.000001), "{}", v[0]);
        assert!(close(v[1], -0.9995, 0.0001), "{}", v[1]);
        assert!(close(v[2], 0.9995, 0.0001), "{}", v[2]);
        assert_eq!(v[3], -32.0);
        assert_eq!(v[4], 32.0);
    }

    #[test]
    fn the_escape_example_parses_and_evaluates() {
        // 6.1: keys (0, 0), (1, 0.5), (2, 0), shape 0, T = C = B ≈ 0.000488.
        let red = curve_bytes(1, 1, &[(0.0, 0.0, 0), (1.0, 0.5, 0), (2.0, 0.0, 0)], 32768);
        let bytes = file_with_red(red);
        let e = PostProcessEffect::parse(&bytes).unwrap();
        assert_eq!(e.color_base.leading, f32::from_bits(0x7C));
        assert_eq!(e.length(), 2.0);
        let r = &e.color_base.curves[0];
        let want = [
            (0.0, 0.0),
            (0.25, 0.14833),
            (0.5, 0.31241),
            (1.0, 0.5),
            (1.5, 0.31253),
            (2.0, 0.0),
            (3.0, 0.0),
        ];
        for (t, v) in want {
            let got = r.at(t).unwrap();
            assert!(close(got, v, 0.00001), "at {t}: {got}, want {v}");
        }
        let v = e.values(0.5).unwrap();
        assert!(close(v.color_base[0], 0.81241, 0.00001));
        assert_eq!(v.color_base[1], 0.5);
        assert_eq!(v.color_gray, [0.333; 3]);
        assert_eq!(v.color_add, [0.0; 3]);
        assert_eq!(v.noise, [0.0, 1.0, 30.0]);
        assert_eq!((v.blur, v.gray, v.dual), (0.0, 0.0, [0.0; 2]));
    }

    #[test]
    fn a_short_file_is_unestablished() {
        let red = curve_bytes(1, 1, &[(0.0, 0.0, 0)], 32768);
        let bytes = file_with_red(red);
        assert!(PostProcessEffect::parse(&bytes[..bytes.len() - 1]).is_err());
        assert!(PostProcessEffect::parse(&[]).is_err());
    }

    #[test]
    fn shape_4_keys_have_no_reals() {
        let red = curve_bytes(1, 1, &[(0.0, 1.0, 4), (1.0, 7.0, 4), (2.0, 3.0, 4)], 0);
        let e = PostProcessEffect::parse(&file_with_red(red)).unwrap();
        let r = &e.color_base.curves[0];
        assert_eq!(r.keys[1].tension, 0.0);
        // 6.4, E10.
        assert_eq!(r.at(0.5), Ok(1.0));
        assert_eq!(r.at(1.0), Ok(7.0));
        assert_eq!(r.at(1.99), Ok(7.0));
    }

    #[test]
    fn non_increasing_times_are_unestablished() {
        let red = curve_bytes(1, 1, &[(0.0, 1.0, 3), (0.0, 2.0, 3)], 32768);
        assert!(PostProcessEffect::parse(&file_with_red(red)).is_err());
    }

    #[test]
    fn noise_curves_and_their_scale() {
        // 5 step 3: a keyed fps curve × 100; a keyed grain of value 0 is 0.
        let e = PostProcessEffect {
            noise_fps: curve(1, 1, &[(0.0, 0.15)], 3),
            noise_grain: curve(1, 1, &[(0.0, 0.0)], 3),
            noise_intensity: curve(1, 1, &[(0.0, 1.0)], 3),
            ..PostProcessEffect::default()
        };
        let v = e.values(5.0).unwrap();
        assert!(close(v.noise[2], 15.0, 0.00001));
        assert_eq!(v.noise[1], 0.0);
        assert_eq!(v.noise[0], 1.0);
    }

    #[test]
    fn behaviours_outside_the_keys() {
        // 6.4, E5 – E9.
        let c = curve(2, 2, &[(0.0, 0.0), (2.0, 1.0), (4.0, 0.0)], 3);
        for t in [5.0, -1.0, 9.0] {
            assert_eq!(c.at(t), Ok(0.5), "repeat at {t}");
        }
        let c = curve(1, 3, &[(0.0, 0.0), (4.0, 2.0)], 3);
        assert_eq!(c.at(5.0), Ok(1.5));
        assert_eq!(c.at(9.0), Ok(0.5));
        let c = curve(4, 4, &[(0.0, 0.0), (4.0, 2.0)], 3);
        assert_eq!(c.at(5.0), Ok(2.5));
        assert_eq!(c.at(-1.0), Ok(-0.5));
        let c = curve(5, 5, &[(0.0, 0.0), (4.0, 2.0)], 3);
        assert_eq!(c.at(-2.0), Ok(-1.0));
        assert_eq!(c.at(6.0), Ok(3.0));
        let c = curve(0, 1, &[(1.0, 3.0), (2.0, 5.0)], 3);
        assert_eq!(c.at(0.5), Ok(0.0));
        assert_eq!(c.at(2.5), Ok(5.0));
    }

    #[test]
    fn hermite_tangents() {
        // E11, E12.
        let c = curve(1, 1, &[(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)], 0);
        assert!(close(c.at(0.5).unwrap(), 0.625, 1e-6));
        assert!(close(c.at(1.5).unwrap(), 0.625, 1e-6));
        let mut t1 = c.clone();
        for k in &mut t1.keys {
            k.tension = 1.0;
        }
        assert!(close(t1.at(0.5).unwrap(), 0.5, 1e-6));
        // E13.
        let mut c = curve(1, 1, &[(0.0, 0.0), (1.0, 1.0)], 1);
        c.keys[0].h[1] = 2.0;
        assert!(close(c.at(0.5).unwrap(), 0.75, 1e-6));
    }

    #[test]
    fn bezier_segments() {
        // E14.
        let mut c = curve(1, 1, &[(0.0, 0.0), (1.0, 1.0)], 5);
        c.keys[0].h[2] = 0.5;
        c.keys[1].h[0] = -0.5;
        assert!(close(c.at(0.5).unwrap(), 0.5, 1e-4));
        assert!(close(c.at(0.25).unwrap(), 0.1058, 1e-3));
    }

    #[test]
    fn unestablished_cases_are_errors() {
        let c = curve(6, 1, &[(0.0, 0.0), (1.0, 1.0)], 3);
        assert!(c.at(-1.0).is_err());
        let c = curve(1, 1, &[(0.0, 0.0), (1.0, 1.0)], 6);
        assert!(c.at(0.5).is_err());
        // Mirrored outside the keys: first key at 1.
        let c = curve(1, 3, &[(1.0, 0.0), (2.0, 1.0)], 3);
        assert!(c.at(2.5).is_err());
        // Λ = 0.3, t = 15 · 0.3: the disputed quotient's two readings.
        let c = curve(1, 4, &[(0.0, 0.0), (0.3, 1.0)], 3);
        let t = 15.0f32 * 0.3;
        let differ = (t / 0.3f32).floor() != (t * (1.0 / 0.3f32)).floor();
        assert_eq!(c.at(t).is_err(), differ);
    }

    #[test]
    fn few_keys_and_lengths() {
        let c = Curve::default();
        assert_eq!(c.at(3.0), Ok(0.0));
        assert_eq!(c.length(), 0.0);
        let c = curve(0, 0, &[(1.0, 7.0)], 3);
        assert_eq!(c.at(-5.0), Ok(7.0));
        assert_eq!(c.length(), 0.0);
        let mut e = PostProcessEffect {
            noise_fps: curve(1, 1, &[(1.0, 0.0), (6.0, 1.0)], 3),
            ..PostProcessEffect::default()
        };
        e.color_gray.curves[2] = curve(1, 1, &[(0.0, 0.0), (3.0, 1.0)], 3);
        assert_eq!(e.length(), 5.0);
        // A name without `.` reads nothing: the identity (5).
        let v = PostProcessEffect::default().values(1.0).unwrap();
        assert_eq!(v.color_base, [0.5; 3]);
        assert_eq!(v.noise, IDENTITY_NOISE);
    }
}
