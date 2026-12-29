//! LZHUF by Yoshizaki and Okumura: LZSS whose literals and match lengths are
//! coded with an adaptive Huffman tree.

const WINDOW: usize = 4096;
/// Longest match.
const LOOKAHEAD: usize = 60;
const THRESHOLD: usize = 2;
/// Literals, then match lengths.
const SYMBOLS: usize = 256 - THRESHOLD + LOOKAHEAD;
const NODES: usize = SYMBOLS * 2 - 1;
const ROOT: usize = NODES - 1;
const MAX_FREQUENCY: u16 = 0x8000;

/// Adaptive Huffman tree. Nodes are kept sorted by frequency; `son` holds the
/// first of two adjacent children, or `NODES + symbol` for a leaf.
struct Tree {
    /// One longer than the tree: a sentinel ends the search for a swap.
    frequency: [u16; NODES + 1],
    /// Parent of each node, then the leaf of each symbol.
    parent: [usize; NODES + SYMBOLS],
    son: [usize; NODES],
}

impl Tree {
    fn new() -> Self {
        let mut tree =
            Self { frequency: [0; NODES + 1], parent: [0; NODES + SYMBOLS], son: [0; NODES] };
        for symbol in 0..SYMBOLS {
            tree.frequency[symbol] = 1;
            tree.son[symbol] = symbol + NODES;
            tree.parent[symbol + NODES] = symbol;
        }
        for (node, child) in (SYMBOLS..=ROOT).zip((0..).step_by(2)) {
            tree.frequency[node] = tree.frequency[child] + tree.frequency[child + 1];
            tree.son[node] = child;
            tree.parent[child] = node;
            tree.parent[child + 1] = node;
        }
        tree.frequency[NODES] = u16::MAX;
        tree
    }

    fn decode(&mut self, bits: &mut Bits) -> usize {
        let mut node = self.son[ROOT];
        while node < NODES {
            node = self.son[node + usize::from(bits.bit())];
        }
        self.count(node - NODES);
        node - NODES
    }

    /// Counts one more use of `symbol` and restores the order.
    fn count(&mut self, symbol: usize) {
        if self.frequency[ROOT] == MAX_FREQUENCY {
            self.rebuild();
        }
        let mut node = self.parent[symbol + NODES];
        loop {
            self.frequency[node] += 1;
            let frequency = self.frequency[node];
            if frequency > self.frequency[node + 1] {
                let mut last = node + 1;
                while frequency > self.frequency[last + 1] {
                    last += 1;
                }
                self.frequency.swap(node, last);
                self.son.swap(node, last);
                self.adopt(node);
                self.adopt(last);
                node = last;
            }
            if node == ROOT {
                break;
            }
            node = self.parent[node];
        }
    }

    /// Points the children of `node` back at it.
    fn adopt(&mut self, node: usize) {
        let son = self.son[node];
        self.parent[son] = node;
        if son < NODES {
            self.parent[son + 1] = node;
        }
    }

    /// Halves all frequencies and builds the tree anew.
    fn rebuild(&mut self) {
        let mut leaves = 0;
        for node in 0..NODES {
            if self.son[node] >= NODES {
                self.frequency[leaves] = self.frequency[node].div_ceil(2);
                self.son[leaves] = self.son[node];
                leaves += 1;
            }
        }
        for (node, child) in (SYMBOLS..NODES).zip((0..).step_by(2)) {
            let frequency = self.frequency[child] + self.frequency[child + 1];
            let at = self.frequency[..node].partition_point(|&f| f <= frequency);
            self.frequency.copy_within(at..node, at + 1);
            self.son.copy_within(at..node, at + 1);
            self.frequency[at] = frequency;
            self.son[at] = child;
        }
        for node in 0..NODES {
            self.adopt(node);
        }
    }
}

/// Bits, most significant first; zeros after the end.
struct Bits<'a> {
    input: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> bool {
        let byte = self.input.get(self.at / 8).copied().unwrap_or(0);
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        bit == 1
    }

    fn bits(&mut self, count: usize) -> usize {
        (0..count).fold(0, |value, _| value << 1 | usize::from(self.bit()))
    }

    fn exhausted(&self) -> bool {
        self.at > self.input.len() * 8
    }

    /// Match distance: the upper six bits have a fixed prefix code of 3 to 8
    /// bits, the lower six are stored as they are.
    fn distance(&mut self) -> usize {
        // For each code length: how many codes of that length exist.
        const CODES: [(usize, usize); 6] = [(3, 1), (4, 3), (5, 8), (6, 12), (7, 24), (8, 16)];
        let mut code = self.bits(2);
        let mut first_code = 0;
        let mut first_value = 0;
        for (_, count) in CODES {
            code = code << 1 | self.bits(1);
            first_code <<= 1;
            if code < first_code + count {
                return (first_value + code - first_code) << 6 | self.bits(6);
            }
            first_code += count;
            first_value += count;
        }
        unreachable!("the prefix code is complete")
    }
}

/// Decodes up to `size` bytes; fewer if the input ends early.
pub fn decode(input: &[u8], size: usize) -> Vec<u8> {
    let mut window = [b' '; WINDOW];
    let mut at = WINDOW - LOOKAHEAD;
    let mut out = Vec::with_capacity(size);
    let mut tree = Tree::new();
    let mut bits = Bits { input, at: 0 };
    while out.len() < size {
        let symbol = tree.decode(&mut bits);
        let (from, length) = if let Ok(literal) = u8::try_from(symbol) {
            window[at] = literal;
            (at, 1)
        } else {
            ((at + WINDOW - 1 - bits.distance()) % WINDOW, symbol - 255 + THRESHOLD)
        };
        if bits.exhausted() {
            break;
        }
        for i in 0..length.min(size - out.len()) {
            let byte = window[(from + i) % WINDOW];
            window[at] = byte;
            at = (at + 1) % WINDOW;
            out.push(byte);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_stays_consistent_through_rebuilds() {
        let mut tree = Tree::new();
        for i in 0..100_000_usize {
            tree.count(i * i % 97 % SYMBOLS);
        }
        assert!(tree.frequency[..NODES].is_sorted());
        for node in 0..NODES {
            let son = tree.son[node];
            assert_eq!(tree.parent[son], node);
            if son < NODES {
                assert_eq!(tree.frequency[node], tree.frequency[son] + tree.frequency[son + 1]);
            }
        }
    }

    #[test]
    fn distance_code_boundaries() {
        for (input, distance) in [
            ([0x00, 0x00], 0),
            ([0x1f, 0x80], 63),
            ([0x20, 0x00], 1 << 6),
            ([0x50, 0x00], 4 << 6),
            ([0xff, 0xfc], 4095),
        ] {
            assert_eq!(Bits { input: &input, at: 0 }.distance(), distance, "{input:x?}");
        }
    }

    #[test]
    fn truncated_input_ends() {
        assert!(decode(&[], 100).len() < 100);
    }
}
