//! Models of items and projectiles: `*.3D` in `OBJ3D.LIB`, which are text.

use anyhow::{Context, Result, ensure};
use std::str::FromStr;

const MAX_ITEMS: usize = 1 << 16;

/// The second axis points down; the bottom of items is at 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub vertices: Vec<[f32; 3]>,
    pub faces: Vec<Face>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Always valid indices into the model's vertices.
    pub vertices: [usize; 3],
    pub uv: [[f32; 2]; 3],
    /// Entry of `TEXTUR3D.LIB`.
    pub texture: String,
}

impl Model {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut text = str::from_utf8(data).context("not text")?;
        let count: usize = next(&mut text).context("number of vertices")?;
        ensure!(count <= MAX_ITEMS, "too many vertices: {count}");
        let scale: f32 = next(&mut text).context("scale")?;
        let mut vertices = Vec::new();
        for i in 0..count {
            let mut vertex = [0.0; 3];
            for value in &mut vertex {
                *value = next::<f32>(&mut text).with_context(|| format!("vertex {i}"))? * scale;
            }
            vertices.push(vertex);
        }
        let count: usize = next(&mut text).context("number of faces")?;
        ensure!(count <= MAX_ITEMS, "too many faces: {count}");
        // One line each, as some lack a number.
        let mut lines = text.lines().filter(|line| !line.trim().is_empty());
        let mut faces = Vec::new();
        for i in 0..count {
            let line = lines.next().with_context(|| format!("no face {i}"))?;
            let row: Vec<_> = line.split_whitespace().collect();
            faces.push(Face::parse(&row, vertices.len()).with_context(|| format!("face {i}"))?);
        }
        ensure!(lines.next().is_none(), "unexpected text after the model");
        Ok(Self { vertices, faces })
    }
}

/// Takes a number off the start of a text.
fn next<T: FromStr>(text: &mut &str) -> Result<T> {
    let start = text.trim_start();
    let (word, rest) = start.split_at(start.find(char::is_whitespace).unwrap_or(start.len()));
    *text = rest;
    word.parse().ok().with_context(|| format!("invalid number: {word:?}"))
}

impl Face {
    /// The number of corners, their vertices, their texture coordinates, a
    /// color that is always white and once incomplete, the texture.
    fn parse(row: &[&str], vertex_count: usize) -> Result<Self> {
        let corners: usize = number(row, 0)?;
        ensure!(corners == 3, "{corners} corners instead of 3");
        let mut vertices = [0; 3];
        for (i, vertex) in vertices.iter_mut().enumerate() {
            *vertex = number(row, 1 + i)?;
            ensure!(*vertex < vertex_count, "no vertex {vertex}");
        }
        let mut uv = [[0.0; 2]; 3];
        for (i, value) in uv.as_flattened_mut().iter_mut().enumerate() {
            *value = number(row, 4 + i)?;
        }
        let texture = row.get(10..).and_then(<[_]>::last).context("no texture")?;
        ensure!(texture.parse::<f32>().is_err(), "no texture");
        Ok(Self { vertices, uv, texture: (*texture).to_owned() })
    }
}

fn number<T: FromStr>(row: &[&str], column: usize) -> Result<T> {
    let word = row.get(column).with_context(|| format!("no column {column}"))?;
    word.parse().ok().with_context(|| format!("invalid number: {word}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: &str = "3 \r\n1.5\r\n0 0 0\r\n2 0 0\r\n0 -4 0\r\n1\r\n\
        3 0 1 2 0 0 1 0 0 0.5 1 1 1 BOX.A\r\n";

    #[test]
    fn reads_scaled_triangles() -> Result<()> {
        let model = Model::parse(TRIANGLE.as_bytes())?;
        assert_eq!(model.vertices[2], [0.0, -6.0, 0.0]);
        assert_eq!(model.faces.len(), 1);
        assert_eq!(model.faces[0].vertices, [0, 1, 2]);
        assert_eq!(model.faces[0].uv, [[0.0, 0.0], [1.0, 0.0], [0.0, 0.5]]);
        assert_eq!(model.faces[0].texture, "BOX.A");
        Ok(())
    }

    #[test]
    fn rejects_damaged_models() {
        let broken = [
            TRIANGLE.replace("3 0 1 2", "3 0 1 3"),
            TRIANGLE.replace("3 0 1 2", "4 0 1 2"),
            TRIANGLE.replace(" BOX.A", ""),
            TRIANGLE.replace("3 \r", "99999999999 \r"),
            format!("{TRIANGLE}1"),
            String::new(),
        ];
        for text in broken {
            assert!(Model::parse(text.as_bytes()).is_err(), "{text}");
        }
    }
}
