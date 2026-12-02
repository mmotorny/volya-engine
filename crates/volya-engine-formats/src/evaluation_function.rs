// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! An evaluation function's file, `ai\alife\*.efd` and `ai\common\*.efd`
//! (docs/behavior/evaluation-functions.md section 2): its inputs, the
//! store number it takes, its range, its patterns and their values.
//! Loading it into the store (3.1) is the engine's
//! (`volya_engine_core::evaluation_functions`).

use std::io;

use crate::packet::{Reader, Writer};

/// The only version read (2, 3.1).
pub const VERSION: u32 = 1;

/// An input (2): the function that gives it and its number of classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// The number of classes *c*.
    pub value_count: u32,
    /// The store number of the function that gives it.
    pub number: u32,
}

/// An evaluation function's file (2).
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationFunctionFile {
    pub inputs: Vec<Input>,
    /// The store number this function takes.
    pub own_number: u32,
    /// The range used when this function is itself an input (4.2).
    pub minimum: f32,
    pub maximum: f32,
    /// Each pattern's input positions (0 … *n* − 1).
    pub patterns: Vec<Vec<u32>>,
    /// The values of pattern 0, then pattern 1, …
    pub values: Vec<f32>,
}

/// The first word of a file of another version (3.1): the version, if
/// the file is not of [`VERSION`].
pub fn version_of(bytes: &[u8]) -> io::Result<u32> {
    let mut r = Reader::new(bytes);
    let version = r.u32()?;
    r.u32()?;
    Ok(version)
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl EvaluationFunctionFile {
    /// Reads the fields in the order of section 2 and nothing after the
    /// values. A file of another version is an error (the loader reports
    /// it as 3.1 says, after [`version_of`]); so is one that ends early or
    /// whose counts overflow (what the original does then is outside the
    /// spec: every shipped file is consumed exactly).
    pub fn read(bytes: &[u8]) -> io::Result<Self> {
        let mut r = Reader::new(bytes);
        let version = r.u32()?;
        // The second word is read together with the version, not used.
        r.u32()?;
        if version != VERSION {
            return Err(invalid(format!("evaluation function version {version}")));
        }
        let n = r.u32()? as usize;
        let value_counts = (0..n).map(|_| r.u32()).collect::<io::Result<Vec<_>>>()?;
        let numbers = (0..n).map(|_| r.u32()).collect::<io::Result<Vec<_>>>()?;
        let inputs = value_counts
            .into_iter()
            .zip(numbers)
            .map(|(value_count, number)| Input {
                value_count,
                number,
            })
            .collect::<Vec<_>>();
        let own_number = r.u32()?;
        let minimum = r.float()?;
        let maximum = r.float()?;
        let p = r.u32()? as usize;
        let mut patterns = Vec::new();
        let mut total = 0usize;
        for _ in 0..p {
            let m = r.u32()? as usize;
            let positions = (0..m).map(|_| r.u32()).collect::<io::Result<Vec<_>>>()?;
            let mut count = 1usize;
            for &q in &positions {
                let c = inputs
                    .get(q as usize)
                    .ok_or_else(|| invalid(format!("pattern input position {q} of {n}")))?;
                count = count
                    .checked_mul(c.value_count as usize)
                    .ok_or_else(|| invalid("pattern value count overflows".into()))?;
            }
            total = total
                .checked_add(count)
                .ok_or_else(|| invalid("value count overflows".into()))?;
            patterns.push(positions);
        }
        if total > r.rest().len() / 4 {
            return Err(invalid(format!(
                "{total} values wanted, {} bytes left",
                r.rest().len()
            )));
        }
        let values = (0..total)
            .map(|_| r.float())
            .collect::<io::Result<Vec<_>>>()?;
        Ok(EvaluationFunctionFile {
            inputs,
            own_number,
            minimum,
            maximum,
            patterns,
            values,
        })
    }

    /// The file's bytes (2), version 1 with a second word of 1, for
    /// synthetic files.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u32(VERSION);
        w.u32(1);
        w.u32(self.inputs.len() as u32);
        for i in &self.inputs {
            w.u32(i.value_count);
        }
        for i in &self.inputs {
            w.u32(i.number);
        }
        w.u32(self.own_number);
        w.float(self.minimum);
        w.float(self.maximum);
        w.u32(self.patterns.len() as u32);
        for p in &self.patterns {
            w.u32(p.len() as u32);
            for &q in p {
                w.u32(q);
            }
        }
        for &v in &self.values {
            w.float(v);
        }
        w.into_inner()
    }

    /// A function of `inputs` (value count, number) with one pattern of
    /// all of them in order, as every shipped file (2).
    pub fn of_one_pattern(
        inputs: &[(u32, u32)],
        own_number: u32,
        (minimum, maximum): (f32, f32),
        values: Vec<f32>,
    ) -> Self {
        EvaluationFunctionFile {
            inputs: (inputs.iter())
                .map(|&(value_count, number)| Input {
                    value_count,
                    number,
                })
                .collect(),
            own_number,
            minimum,
            maximum,
            patterns: vec![(0..inputs.len() as u32).collect()],
            values,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::Writer;

    fn file(inputs: &[(u32, u32)], own: u32, range: (f32, f32), values: &[f32]) -> Vec<u8> {
        EvaluationFunctionFile::of_one_pattern(inputs, own, range, values.to_vec()).to_bytes()
    }

    #[test]
    fn reads_the_fields_in_order() {
        let bytes = file(
            &[(3, 24), (2, 0)],
            61,
            (1.0, 100.0),
            &[1., 2., 3., 4., 5., 6.],
        );
        let f = EvaluationFunctionFile::read(&bytes).unwrap();
        assert_eq!(
            f.inputs,
            [
                Input {
                    value_count: 3,
                    number: 24
                },
                Input {
                    value_count: 2,
                    number: 0
                }
            ]
        );
        assert_eq!(f.own_number, 61);
        assert_eq!((f.minimum, f.maximum), (1.0, 100.0));
        assert_eq!(f.patterns, [vec![0, 1]]);
        assert_eq!(f.values, [1., 2., 3., 4., 5., 6.]);
    }

    #[test]
    fn two_patterns_take_the_product_of_their_value_counts() {
        let mut w = Writer::new();
        for v in [1, 0, 2, 3, 4, 21, 22, 70] {
            w.u32(v);
        }
        w.float(0.0);
        w.float(10.0);
        w.u32(2);
        w.u32(1);
        w.u32(1);
        w.u32(2);
        w.u32(1);
        w.u32(0);
        for k in 0..16 {
            w.float(k as f32);
        }
        let f = EvaluationFunctionFile::read(&w.into_inner()).unwrap();
        assert_eq!(f.patterns, [vec![1], vec![1, 0]]);
        assert_eq!(f.values.len(), 4 + 12);
    }

    #[test]
    fn another_version_and_a_short_file_are_errors() {
        let mut bytes = file(&[(2, 0)], 61, (0.0, 1.0), &[1., 2.]);
        assert_eq!(version_of(&bytes).unwrap(), 1);
        bytes[0] = 2;
        assert_eq!(version_of(&bytes).unwrap(), 2);
        assert!(EvaluationFunctionFile::read(&bytes).is_err());
        bytes[0] = 1;
        bytes.truncate(bytes.len() - 1);
        assert!(EvaluationFunctionFile::read(&bytes).is_err());
    }
}
