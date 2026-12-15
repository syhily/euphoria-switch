#[derive(Clone, Debug)]
pub struct Mt19937 {
    mt: [u32; 624],
    index: usize,
}

impl Mt19937 {
    pub fn new(seed: u32) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = seed;
        for i in 1..624 {
            mt[i] = 1_812_433_253u32
                .wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self { mt, index: 624 }
    }

    pub fn next_u32(&mut self) -> u32 {
        const N: usize = 624;
        const M: usize = 397;
        const MATRIX_A: u32 = 0x9908_b0df;
        const UPPER: u32 = 0x8000_0000;
        const LOWER: u32 = 0x7fff_ffff;

        if self.index >= N {
            for kk in 0..N {
                let y = (self.mt[kk] & UPPER) | (self.mt[(kk + 1) % N] & LOWER);
                let mut v = self.mt[(kk + M) % N] ^ (y >> 1);
                if y & 1 != 0 {
                    v ^= MATRIX_A;
                }
                self.mt[kk] = v;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_sequence_seed_5489() {
        let mut r = Mt19937::new(5489);
        assert_eq!(r.next_u32(), 3_499_211_612);
        assert_eq!(r.next_u32(), 581_869_302);
        assert_eq!(r.next_u32(), 3_890_346_734);
    }

    /// `reverse/evidence/p1_word_font_math_win_vectors.json` `p1_4_math_and_math3d` (real
    /// `MATH` handler `0x440714`): the float functions return the IEEE doubles the port's
    /// `op_math` arms compute, and `RND[SET=10 SET2=20]` on the MT19937 standard seed 5489 gives
    /// `10 + (first_u32 % 11) = 16`, the same with the bounds reversed (sorted).
    #[test]
    fn math_functions_and_rnd_match_0474_vectors() {
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p1_word_font_math_win_vectors.flat.tsv"
        ));
        let val = |name: &str| -> f64 {
            get(&evidence, &format!("p1_4_math_and_math3d.{name}.val"))
                .parse()
                .unwrap()
        };
        let close = |name: &str, got: f64| {
            let want = val(name);
            assert!((got - want).abs() < 1e-9, "{name}: {got} vs {want}");
            assert_eq!(
                get(&evidence, &format!("p1_4_math_and_math3d.{name}.ret"))
                    .parse::<i64>()
                    .unwrap(),
                0
            );
        };
        close("sin_pi_2", (std::f64::consts::FRAC_PI_2).sin());
        close("cos_pi", (std::f64::consts::PI).cos());
        close("sqrt_9", 9.0_f64.sqrt());
        close("pow_2_5", 2.0_f64.powf(5.0));
        close("atan2_1_1", 1.0_f64.atan2(1.0));
        let mut rng = Mt19937::new(5489);
        let first = u64::from(rng.next_u32());
        let expected = int(get(
            &evidence,
            "p1_4_math_and_math3d.rnd_mt19937_seed5489_10_20",
        ));
        assert_eq!(10 + (first % 11) as i64, expected);
        assert_eq!(
            int(get(&evidence, "p1_4_math_and_math3d.rnd_reversed_20_10")),
            expected
        );
        assert_eq!(int(get(&evidence, "p1_4_math_and_math3d.math3d_ret")), 0);
    }
}
