//! Zufallsfolge aus festem Startwert (SplitMix64). Eigene Umsetzung, damit dieselbe Folge auch nach einer neuen Fassung einer
//! Bibliothek entsteht: Gleicher Seed heißt gleiche Koordinaten (INTEG-186).
#[derive(Debug, Clone)]
pub(super) struct Rng(u64);

impl Rng {
    /// `stream` trennt die Folgen der Teilschritte.
    pub(super) fn new(seed: u64, stream: u64) -> Self {
        let mut rng = Self(seed ^ stream.wrapping_mul(0xD6E8_FEB8_6659_FD93));
        rng.next();
        rng
    }
    pub(super) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Gleichverteilt in `0..n`; `n` > 0.
    pub(super) fn below(&mut self, n: usize) -> usize {
        // Hohe Bits des 128-Bit-Produkts; die Abweichung von der Gleichverteilung liegt unter n / 2^64.
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
    /// Gleichverteilt in `[0, 1)`.
    pub(super) fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
    /// Gleichverteilt in `[-1, 1)`.
    pub(super) fn signed(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
    }
}
