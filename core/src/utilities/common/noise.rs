//! Made-up bad input for tests. The same seed gives the same input, so a failure can be repeated
//! (copyhare-docs: phases/phase-12-quality).
//! `COPYHARE_NOISE_CASES` runs more cases, `COPYHARE_NOISE_SEED` others.

/// A small random generator (splitmix64); good enough to break parsers, never for secrets.
pub struct Noise(u64);

/// Characters that mean something to a shell, Windows, a path, or our own formats.
const NASTY: &[char] = &[
    '\'', '"', '`', '$', '(', ')', ';', '&', '|', '<', '>', '*', '?', '\\', '/', ':', '.', ' ',
    '\t', '\n', '\r', '\0', '-', '~', '#', '%', '!', '{', '}', '\u{7f}', 'é', 'س', '日', '🎮',
    '\u{202e}', '\u{200b}', '¹', 'a', 'Z', '0', '9',
];

/// Runs `test` for many cases; a failure names the case to repeat.
pub fn for_each_case(usual: u64, test: impl Fn(&mut Noise)) {
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let cases = number("COPYHARE_NOISE_CASES").unwrap_or(usual);
    let first = number("COPYHARE_NOISE_SEED").unwrap_or(0);
    for seed in first..first + cases {
        let run = std::panic::AssertUnwindSafe(|| test(&mut Noise(seed)));
        if let Err(panic) = std::panic::catch_unwind(run) {
            eprintln!("bad input: repeat with COPYHARE_NOISE_SEED={seed} COPYHARE_NOISE_CASES=1");
            std::panic::resume_unwind(panic);
        }
    }
}

impl Noise {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// 0 to `end - 1`.
    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    /// A name of nasty characters.
    pub fn name(&mut self) -> String {
        let length = 1 + self.below(12);
        (0..length).map(|_| *self.pick(NASTY)).collect()
    }

    /// `good` with one to four things wrong: cut off, bytes changed, repeated, taken out, or put in.
    pub fn damage(&mut self, good: &[u8]) -> Vec<u8> {
        let mut bad = good.to_vec();
        for _ in 0..1 + self.below(4) {
            let at = self.below(bad.len());
            let end = (at + 1 + self.below(40)).min(bad.len());
            match self.below(6) {
                0 => bad.truncate(at),
                1 if at < end => bad[at] = self.next() as u8,
                2 if at < end => {
                    bad.drain(at..end);
                }
                3 => {
                    let again = bad[at..end].to_vec();
                    bad.splice(at..at, again);
                }
                4 => {
                    let number =
                        self.pick(&["-1", "18446744073709551615", "9223372036854775807", ""]);
                    bad.splice(at..end, number.bytes());
                }
                _ => {
                    let name = self.name();
                    bad.splice(at..at, name.bytes());
                }
            }
        }
        bad
    }

    /// The same for text.
    pub fn damage_text(&mut self, good: &str) -> String {
        String::from_utf8_lossy(&self.damage(good.as_bytes())).into_owned()
    }
}
