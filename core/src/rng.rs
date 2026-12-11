use crate::piece::PieceKind;

/// SplitMix64: a tiny deterministic generator, so the core needs no crates
/// and a seed always replays the same game.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// Deals the seven pieces in shuffled bags, so no shape is starved for long.
#[derive(Clone, Debug)]
pub struct Bag {
    rng: Rng,
    remaining: Vec<PieceKind>,
}

impl Bag {
    pub fn new(seed: u64) -> Self {
        Bag {
            rng: Rng::new(seed),
            remaining: Vec::with_capacity(PieceKind::ALL.len()),
        }
    }

    pub fn next_piece(&mut self) -> PieceKind {
        if self.remaining.is_empty() {
            self.remaining.extend(PieceKind::ALL);
            // Fisher-Yates shuffle.
            for i in (1..self.remaining.len()).rev() {
                let j = self.rng.below(i + 1);
                self.remaining.swap(i, j);
            }
        }
        self.remaining.pop().expect("bag was just refilled")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bag_holds_all_seven() {
        let mut bag = Bag::new(42);
        for _ in 0..10 {
            let mut dealt: Vec<_> = (0..7).map(|_| bag.next_piece()).collect();
            dealt.sort_by_key(|k| *k as u8);
            assert_eq!(dealt, PieceKind::ALL.to_vec());
        }
    }
}
