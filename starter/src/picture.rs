//! The window as a picture, to look at it without one. Slow and simple.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels"
)]

use anyhow::Result;
use eframe::egui::epaint::{ClippedPrimitive, ImageData, Mesh, Primitive, Vertex};
use eframe::egui::{Color32, Pos2, Rect, TextureId, TexturesDelta, pos2};
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

pub struct Texture {
    width: usize,
    pixels: Vec<Color32>,
}

pub type Textures = HashMap<TextureId, Texture>;

/// Takes over new textures and changed parts of them.
pub fn change(textures: &mut Textures, mut delta: TexturesDelta) {
    for (id, delta) in
        delta.set.drain().flat_map(|(id, all)| all.into_iter().map(move |delta| (id, delta)))
    {
        let ImageData::Color(image) = delta.image;
        let [width, _] = image.resolution();
        let Some([left, top]) = delta.pos else {
            textures.insert(id, Texture { width, pixels: image.pixels().to_vec() });
            continue;
        };
        let texture = textures.get_mut(&id).expect("a texture before its change");
        for (row, pixels) in image.pixels().chunks(width).enumerate() {
            let start = (top + row) * texture.width + left;
            texture.pixels[start..start + pixels.len()].copy_from_slice(pixels);
        }
    }
}

pub fn save(
    path: &Path,
    size: [usize; 2],
    shapes: &[ClippedPrimitive],
    textures: &Textures,
) -> Result<()> {
    let mut picture = vec![[0.0; 3]; size[0] * size[1]];
    for ClippedPrimitive { clip_rect, primitive } in shapes {
        if let Primitive::Mesh(mesh) = primitive {
            paint(&mut picture, size, mesh, *clip_rect, &textures[&mesh.texture_id]);
        }
    }
    let pixels: Vec<u8> = picture.into_iter().flatten().map(|value: f32| value as u8).collect();
    let mut encoder = png::Encoder::new(File::create(path)?, size[0] as u32, size[1] as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}

fn paint(picture: &mut [[f32; 3]], size: [usize; 2], mesh: &Mesh, clip: Rect, texture: &Texture) {
    for corners in mesh.indices.chunks(3) {
        let corners = [0, 1, 2].map(|i| mesh.vertices[corners[i] as usize]);
        let places = corners.map(|corner| corner.pos);
        let whole = area(places[0], places[1], places[2]);
        let bounds = Rect::from_points(&places).intersect(clip);
        if whole == 0.0 || !bounds.is_positive() {
            continue;
        }
        let range =
            |from: f32, to: f32, most| from.max(0.0) as usize..(to.ceil() as usize).min(most);
        for y in range(bounds.min.y, bounds.max.y, size[1]) {
            for x in range(bounds.min.x, bounds.max.x, size[0]) {
                let at = pos2(x as f32 + 0.5, y as f32 + 0.5);
                let shares = [1, 2, 0].map(|i| area(places[i], places[(i + 1) % 3], at) / whole);
                if clip.contains(at) && shares.iter().all(|&share| share >= 0.0) {
                    blend(&mut picture[y * size[0] + x], color(corners, shares, texture));
                }
            }
        }
    }
}

/// Twice the area of a triangle, negative if it turns the other way.
fn area(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn color(corners: [Vertex; 3], shares: [f32; 3], texture: &Texture) -> [f32; 4] {
    let mix = |value: &dyn Fn(&Vertex) -> f32| -> f32 {
        corners.iter().zip(shares).map(|(corner, share)| value(corner) * share).sum()
    };
    let height = texture.pixels.len() / texture.width;
    let texel = |part: f32, size: usize| ((part * size as f32) as usize).min(size - 1);
    let column = texel(mix(&|corner| corner.uv.x), texture.width);
    let row = texel(mix(&|corner| corner.uv.y), height);
    let light = texture.pixels[row * texture.width + column].to_array();
    [0, 1, 2, 3]
        .map(|i| mix(&|corner| f32::from(corner.color.to_array()[i])) * f32::from(light[i]) / 255.0)
}

/// Colors already have their own opacity in them.
fn blend(pixel: &mut [f32; 3], color: [f32; 4]) {
    for (value, new) in pixel.iter_mut().zip(color) {
        *value = *value * (1.0 - color[3] / 255.0) + new;
    }
}
