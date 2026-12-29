//! The slant transform: a block as a sum of steps, slopes and waves.

/// From coefficients to pixels, twice as many bits on the way.
pub fn invert(values: &mut [i32], size: usize) {
    let line = if size == 8 { eight } else { four };
    let mut part = [0; 8];
    for column in 0..size {
        for (i, value) in part[..size].iter_mut().enumerate() {
            *value = values[i * size + column];
        }
        line(&mut part);
        for (i, value) in part[..size].iter().enumerate() {
            values[i * size + column] = *value;
        }
    }
    for row in values.chunks_exact_mut(size) {
        part[..size].copy_from_slice(row);
        line(&mut part);
        for (value, part) in row.iter_mut().zip(part) {
            *value = (part + 1) >> 1;
        }
    }
}

/// Four pixels from their average, a slope, and two waves.
fn slope([average, slope, wave, fast]: [i32; 4]) -> [i32; 4] {
    let (first, second) = (average + wave, average - wave);
    let outer = slope + ((slope + 2 * fast + 2) >> 2);
    let inner = ((2 * slope - fast + 2) >> 2) - fast;
    [first + outer, second + inner, second - inner, first - outer]
}

fn four(part: &mut [i32; 8]) {
    let [a, b, c, d, ..] = *part;
    part[..4].copy_from_slice(&slope([a, b, c, d]));
}

fn eight(part: &mut [i32; 8]) {
    let [average, step, wave, tilt, rest @ ..] = *part;
    let both = step + ((-step - 4 * tilt + 4) >> 3);
    let tilt = tilt + ((4 * step - tilt + 4) >> 3);
    let half = |sign: i32| {
        slope([
            average + sign * both,
            tilt + sign * wave,
            rest[0] + sign * rest[1],
            rest[2] - sign * rest[3],
        ])
    };
    part[..4].copy_from_slice(&half(1));
    part[4..].copy_from_slice(&half(-1));
}
