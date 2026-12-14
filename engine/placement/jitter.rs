//! The shelf seed is an integer seed for MT19937. Each draw uses 53 bits
//! from two consecutive words, preserving the strip order across runtimes.

const N: usize = 624;

pub(super) struct Twister {
    state: [u32; N],
    cursor: usize,
}

impl Twister {
    pub(super) fn new(seed: u32) -> Self {
        let mut words = [0u32; N];
        words[0] = 19650218;
        let mix = |v: u32, m| (v ^ (v >> 30)).wrapping_mul(m);
        for i in 1..N {
            words[i] = mix(words[i - 1], 1812433253).wrapping_add(i as u32);
        }
        let mut i = 1;
        for round in 0..(2 * N - 1) {
            if i == N {
                words[0] = words[N - 1];
                i = 1;
            }
            let x = words[i - 1];
            words[i] = if round < N {
                (words[i] ^ mix(x, 1664525)).wrapping_add(seed)
            } else {
                (words[i] ^ mix(x, 1566083941)).wrapping_sub(i as u32)
            };
            i += 1;
        }
        words[0] = 1 << 31;
        Self {
            state: words,
            cursor: N,
        }
    }

    pub(super) fn next(&mut self) -> u32 {
        if self.cursor == N {
            for i in 0..N {
                let v = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % N] & 0x7fff_ffff);
                self.state[i] =
                    self.state[(i + 397) % N] ^ (v >> 1) ^ if v & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.cursor = 0;
        }
        let mut v = self.state[self.cursor];
        self.cursor += 1;
        v ^= v >> 11;
        v ^= (v << 7) & 0x9d2c_5680;
        v ^= (v << 15) & 0xefc6_0000;
        v ^ (v >> 18)
    }

    pub(super) fn draw(&mut self) -> f64 {
        let hi = self.next() >> 5;
        let lo = self.next() >> 6;
        (f64::from(hi) * 67108864. + f64::from(lo)) / 9007199254740992.
    }
}

pub(super) fn by_shelf(seed: u32, count: usize, shelves: &[usize]) -> Vec<f64> {
    let mut result = vec![0.; count];
    if seed != 0 {
        let mut rng = Twister::new(seed);
        for &id in shelves {
            result[id] = -0.8 + 1.6 * rng.draw();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_stream_is_independent_of_skipped_junction_ids() {
        let mut rng = Twister::new(42);
        assert_eq!(rng.draw(), 0.6394267984578837);
        assert_eq!(rng.draw(), 0.025010755222666936);
        let sparse = by_shelf(42, 6, &[2, 4, 5]);
        let dense = by_shelf(42, 3, &[0, 1, 2]);
        assert_eq!([sparse[2], sparse[4], sparse[5]], dense.as_slice());
    }
}
