//! Okumura's LZSS: 4 KiB window, matches of 3 to 18 bytes.

const WINDOW: usize = 4096;
const START: usize = WINDOW - 18;

/// Decodes up to `size` bytes; fewer if the input ends early.
pub fn decode(input: &[u8], size: usize) -> Vec<u8> {
    let mut window = [b' '; WINDOW];
    let mut at = START;
    let mut out = Vec::with_capacity(size);
    let mut input = input.iter().copied();
    'blocks: while let Some(flags) = input.next() {
        for bit in 0..8 {
            if out.len() == size {
                break 'blocks;
            }
            let Some(first) = input.next() else { break 'blocks };
            if flags >> bit & 1 == 1 {
                window[at] = first;
                at = (at + 1) % WINDOW;
                out.push(first);
                continue;
            }
            let Some(second) = input.next() else { break 'blocks };
            let from = usize::from(first) | usize::from(second >> 4) << 8;
            for i in 0..usize::from(second & 15) + 3 {
                if out.len() == size {
                    break 'blocks;
                }
                let byte = window[(from + i) % WINDOW];
                window[at] = byte;
                at = (at + 1) % WINDOW;
                out.push(byte);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_overlapping_match() {
        // "ab", then 6 bytes from 0xfee, where "ab" was written.
        let input = [0b011, b'a', b'b', 0xee, 0xf0 | 3];
        assert_eq!(decode(&input, 8), b"abababab");
        assert_eq!(decode(&input, 5), b"ababa");
        assert_eq!(decode(&input[..3], 8), b"ab");
    }

    #[test]
    fn window_starts_with_spaces() {
        assert_eq!(decode(&[0, 0, 0], 3), b"   ");
    }
}
