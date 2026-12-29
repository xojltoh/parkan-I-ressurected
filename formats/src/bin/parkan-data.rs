//! Inspects the game's data files.

use anyhow::{Context, Result, bail, ensure};
use parkan_formats::archive::Archive;
use parkan_formats::film::Film;
use parkan_formats::image::{self, Palette};
use parkan_formats::indeo3;
use parkan_formats::sprite::{self, Sprite};
use std::io::BufReader;
use std::path::Path;
use std::{env, fs};

const USAGE: &str = "\
Usage:
  parkan-data list ARCHIVE...           list entries
  parkan-data test ARCHIVE...           unpack every entry without saving it
  parkan-data extract ARCHIVE DIR       unpack every entry into DIR
  parkan-data png ARCHIVE PALETTE DIR   save images and sprites as PNG;
                                        PALETTE is an extracted .PAL or .COL
  parkan-data film FILE DIR             save one picture of each second as PNG";

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["list", ref files @ ..] if !files.is_empty() => files.iter().try_for_each(|f| list(f)),
        ["test", ref files @ ..] if !files.is_empty() => files.iter().try_for_each(|f| test(f)),
        ["extract", file, dir] => extract(file, Path::new(dir)),
        ["png", file, palette, dir] => export(file, palette, Path::new(dir)),
        ["film", file, dir] => film(file, Path::new(dir)),
        _ => bail!("{USAGE}"),
    }
}

fn open(file: &str) -> Result<Archive> {
    let data = fs::read(file).with_context(|| format!("read {file}"))?;
    Archive::parse(data).with_context(|| format!("open {file}"))
}

fn list(file: &str) -> Result<()> {
    for entry in open(file)?.entries() {
        println!(
            "{:12} {:>9} {:>9}  {:?}",
            entry.name,
            entry.size,
            entry.packed_size(),
            entry.method
        );
    }
    Ok(())
}

fn test(file: &str) -> Result<()> {
    let archive = open(file)?;
    for entry in archive.entries() {
        archive.read(entry).with_context(|| format!("read {file}"))?;
    }
    println!("{file}: {} entries", archive.entries().len());
    Ok(())
}

fn extract(file: &str, dir: &Path) -> Result<()> {
    let archive = open(file)?;
    fs::create_dir_all(dir)?;
    for entry in archive.entries() {
        ensure!(!entry.name.contains(['/', '\\', ':']), "unsafe entry name {}", entry.name);
        let path = dir.join(&entry.name);
        let mut out =
            fs::File::create_new(&path).with_context(|| format!("create {}", path.display()))?;
        std::io::Write::write_all(&mut out, &archive.read(entry)?)?;
    }
    Ok(())
}

fn export(file: &str, palette: &str, dir: &Path) -> Result<()> {
    let palette = Palette::parse(&fs::read(palette).with_context(|| format!("read {palette}"))?)?;
    let archive = open(file)?;
    fs::create_dir_all(dir)?;
    let mut count = 0;
    for entry in archive.entries() {
        let data = archive.read(entry)?;
        let extension = Path::new(&entry.name).extension().and_then(|ext| ext.to_str());
        let mut png = Vec::new();
        let result = if image::is_texture(&data) {
            image::parse_texture(&data).and_then(|levels| levels[0].write_png(&palette, &mut png))
        } else if sprite::is_sprite(&data) {
            Sprite::parse(&data).and_then(|sprite| sprite.write_png(&palette, &mut png))
        } else if matches!(extension, Some("DIB" | "NGB")) {
            image::parse_bitmap(&data).and_then(|image| image.write_png(&palette, &mut png))
        } else {
            continue;
        };
        result.with_context(|| format!("decode {}", entry.name))?;
        let path = dir.join(format!("{}.png", entry.name));
        let mut out =
            fs::File::create_new(&path).with_context(|| format!("create {}", path.display()))?;
        std::io::Write::write_all(&mut out, &png)?;
        count += 1;
    }
    println!("{count} images");
    Ok(())
}

fn film(file: &str, dir: &Path) -> Result<()> {
    let input = fs::File::open(file).with_context(|| format!("open {file}"))?;
    let mut reel = Film::open(BufReader::new(input)).with_context(|| format!("open {file}"))?;
    let codec = String::from_utf8_lossy(&reel.codec).into_owned();
    println!("{codec}, {} by {}, {} pictures", reel.width, reel.height, reel.len());
    ensure!(codec == "iv32", "pictures of {codec} cannot be read yet");
    let mut decoder = indeo3::Decoder::new(reel.width, reel.height)?;
    fs::create_dir_all(dir)?;
    for i in 0..reel.len() {
        decoder.decode(&reel.picture(i)?).with_context(|| format!("picture {i}"))?;
        if i.is_multiple_of(1000_usize.div_ceil(reel.pause as usize)) {
            let path = dir.join(format!("{i:04}.png"));
            let out = fs::File::create_new(&path)
                .with_context(|| format!("create {}", path.display()))?;
            let size = [reel.width, reel.height].map(u32::try_from);
            let mut png = png::Encoder::new(out, size[0]?, size[1]?);
            png.set_color(png::ColorType::Rgb);
            png.write_header()?.write_image_data(decoder.colors().as_flattened())?;
        }
    }
    Ok(())
}
