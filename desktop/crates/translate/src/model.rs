// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Taken from fxtranslate 0.5.1 by Greg Tatum, src/model.rs (see the crate's
// README.md) and changed: the tensors stay where they are in the file's bytes
// instead of being copied or mapped, every length is checked before it is
// used, and of the element types only the two the web's models have are read.

//! Reads a model: Marian's own file, `*.intgemm.alphas.bin`, little-endian.
//!
//! ```text
//! version: u64, 1 | count: u64
//! count × { length of the name, type, length of the shape, length of the data }, a u64 each
//! count × name, padded with NULs
//! count × shape, an i32 for each number
//! gap: u64 | as many bytes, so that the data begins at a multiple of 256
//! count × data
//! ```
//!
//! The data of a table are its cells, an i8 each, then the scale they were
//! rounded with, an f32. A weight that turns K numbers into N has the shape
//! `[K, N]`, but its cells come as N columns of K.

use std::ops::Range;

use crate::Unusable;

const VERSION: u64 = 1;
/// Marian's `Type` of an f32 and of the rounded cells of a table.
const FLOATS: u64 = 0x404;
const CELLS: u64 = 0x4101;

struct Item {
    name: String,
    kind: u64,
    shape: Vec<usize>,
    data: Range<usize>,
}

/// Where a table's cells lie in the file, and their scale.
pub struct Table {
    pub cells: Range<usize>,
    pub scale: f32,
}

pub struct Model {
    bytes: Vec<u8>,
    items: Vec<Item>,
}

impl Model {
    pub fn read(bytes: Vec<u8>) -> Result<Model, Unusable> {
        let mut reader = Reader {
            bytes: &bytes,
            at: 0,
        };
        if reader.u64()? != VERSION {
            return Err(Unusable("the model has another format"));
        }
        // Nothing is reserved for a count the file claims: each turn of these
        // loops reads on, so a wrong count ends with the file.
        let count = reader.length()?;
        let mut heads = Vec::new();
        for _ in 0..count {
            heads.push((
                reader.length()?,
                reader.u64()?,
                reader.length()?,
                reader.length()?,
            ));
        }
        let mut names = Vec::new();
        for &(length, ..) in &heads {
            let name = &bytes[reader.take(length)?];
            let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
            names.push(String::from_utf8_lossy(name).into_owned());
        }
        let mut shapes = Vec::new();
        for &(_, _, length, _) in &heads {
            let mut shape = Vec::new();
            for _ in 0..length {
                shape.push(reader.size()?);
            }
            shapes.push(shape);
        }
        let gap = reader.length()?;
        reader.take(gap)?;
        let mut items = Vec::new();
        for ((&(_, kind, _, length), name), shape) in heads.iter().zip(names).zip(shapes) {
            items.push(Item {
                name,
                kind,
                shape,
                data: reader.take(length)?,
            });
        }
        Ok(Model { bytes, items })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The file itself, which the tables' ranges point into.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    fn item(&self, name: &str) -> Result<&Item, Unusable> {
        self.items
            .iter()
            .find(|item| item.name == name)
            .ok_or(Unusable("the model lacks a part"))
    }

    /// The table of this name, which must have this shape.
    pub fn table(&self, name: &str, shape: [usize; 2]) -> Result<Table, Unusable> {
        let item = self.item(name)?;
        let count = shape[0].checked_mul(shape[1]);
        if item.kind != CELLS || item.shape != shape {
            return Err(Unusable("a part of the model has another form"));
        }
        let short = Unusable("a part of the model is too short");
        let data = &self.bytes[item.data.clone()];
        let (cells, rest) = count
            .and_then(|count| data.split_at_checked(count))
            .ok_or(short)?;
        let scale = f32::from_le_bytes(*rest.first_chunk::<4>().ok_or(short)?);
        Ok(Table {
            cells: item.data.start..item.data.start + cells.len(),
            scale: usable(scale)?,
        })
    }

    /// The numbers of the tensor of this name, which must have as many.
    pub fn floats(&self, name: &str, count: usize) -> Result<Vec<f32>, Unusable> {
        let item = self.item(name)?;
        let has = item
            .shape
            .iter()
            .try_fold(1usize, |n, &size| n.checked_mul(size));
        if item.kind != FLOATS || has != Some(count) {
            return Err(Unusable("a part of the model has another form"));
        }
        let numbers = self.bytes[item.data.clone()].as_chunks::<4>().0;
        let numbers = numbers
            .get(..count)
            .ok_or(Unusable("a part of the model is too short"))?;
        Ok(numbers
            .iter()
            .map(|&four| f32::from_le_bytes(four))
            .collect())
    }

    /// The scale kept in the tensor of this name.
    pub fn scale(&self, name: &str) -> Result<f32, Unusable> {
        usable(self.floats(name, 1)?[0])
    }

    /// A number from the model's description of itself, lines of `key: value`.
    pub fn setting(&self, key: &str) -> Result<usize, Unusable> {
        let description = &self.bytes[self.item("special:model.yml")?.data.clone()];
        String::from_utf8_lossy(description)
            .lines()
            .find_map(|line| {
                line.strip_prefix(key)?
                    .strip_prefix(':')?
                    .trim()
                    .parse()
                    .ok()
            })
            .ok_or(Unusable("the model does not describe itself"))
    }
}

/// A scale is divided by.
fn usable(scale: f32) -> Result<f32, Unusable> {
    if scale.is_normal() && scale > 0.0 {
        Ok(scale)
    } else {
        Err(Unusable("the model has a wrong scale"))
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    /// The next `length` bytes, if the file has them.
    fn take(&mut self, length: usize) -> Result<Range<usize>, Unusable> {
        let end = self.at.checked_add(length);
        let end = end.filter(|&end| end <= self.bytes.len());
        let start = self.at;
        self.at = end.ok_or(Unusable("the model breaks off"))?;
        Ok(start..self.at)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Unusable> {
        let mut array = [0; N];
        array.copy_from_slice(&self.bytes[self.take(N)?]);
        Ok(array)
    }

    fn u64(&mut self) -> Result<u64, Unusable> {
        self.array().map(u64::from_le_bytes)
    }

    fn length(&mut self) -> Result<usize, Unusable> {
        usize::try_from(self.u64()?).map_err(|_| Unusable("the model breaks off"))
    }

    /// One number of a shape.
    fn size(&mut self) -> Result<usize, Unusable> {
        let size = self.array().map(i32::from_le_bytes)?;
        // A tensor of 2^20 rows or columns would be larger than any model.
        usize::try_from(size)
            .ok()
            .filter(|&size| size <= 1 << 20)
            .ok_or(Unusable("a part of the model has another form"))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A model's file with these parts: name, kind, shape and data.
    pub fn file(parts: &[(&str, u64, &[i32], Vec<u8>)]) -> Vec<u8> {
        let mut file = Vec::new();
        for number in [VERSION, parts.len() as u64] {
            file.extend(number.to_le_bytes());
        }
        for (name, kind, shape, data) in parts {
            let head = [
                name.len() as u64 + 1,
                *kind,
                shape.len() as u64,
                data.len() as u64,
            ];
            file.extend(head.iter().flat_map(|number| number.to_le_bytes()));
        }
        for (name, ..) in parts {
            file.extend(name.bytes());
            file.push(0);
        }
        for (_, _, shape, _) in parts {
            file.extend(shape.iter().flat_map(|size| size.to_le_bytes()));
        }
        file.extend(3u64.to_le_bytes());
        file.extend([0; 3]);
        for (.., data) in parts {
            file.extend(data);
        }
        file
    }

    fn small() -> Vec<u8> {
        let numbers = [1.5f32, -2.0]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        let mut cells = vec![1, 2, 3, 0xff, 0xfe, 0xfd];
        cells.extend(4.0f32.to_le_bytes());
        cells.extend([0; 6]);
        file(&[
            ("bias", FLOATS, &[1, 2], numbers),
            ("weight", CELLS, &[3, 2], cells),
            (
                "special:model.yml",
                0x101,
                &[21],
                b"dim: 7\ndim-emb: 384\n\0".to_vec(),
            ),
        ])
    }

    #[test]
    fn reads_what_a_model_holds() {
        let model = Model::read(small()).unwrap();
        assert_eq!(model.floats("bias", 2), Ok(vec![1.5, -2.0]));
        let table = model.table("weight", [3, 2]).unwrap();
        assert_eq!(model.bytes()[table.cells], [1, 2, 3, 0xff, 0xfe, 0xfd]);
        assert_eq!(table.scale, 4.0);
        assert_eq!(model.setting("dim-emb"), Ok(384));
        assert!(model.setting("dim-").is_err());
        assert!(model.floats("bias", 3).is_err());
        assert!(model.floats("weight", 6).is_err());
        assert!(model.table("weight", [2, 3]).is_err());
        assert!(model.table("nothing", [3, 2]).is_err());
    }

    #[test]
    fn a_damaged_model_is_refused_and_never_stops_the_app() {
        let whole = small();
        for length in 0..whole.len() {
            assert!(Model::read(whole[..length].to_vec()).is_err(), "{length}");
        }
        // Every byte of the lengths turned up: refused, or read with other
        // contents, but never out of bounds.
        for at in 0..whole.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                if let Ok(model) = Model::read(damaged) {
                    let _ = model.floats("bias", 2);
                    let _ = model.table("weight", [3, 2]);
                    let _ = model.setting("dim-emb");
                }
            }
        }
    }
}
