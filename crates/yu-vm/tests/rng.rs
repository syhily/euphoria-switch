#![allow(clippy::unwrap_used)]

use yu_test_support::evidence;
use yu_vm::rng::Mt19937;

#[test]
fn reference_sequence_seed_5489() {
    let mut r = Mt19937::new(5489);
    assert_eq!(r.next_u32(), 3_499_211_612);
    assert_eq!(r.next_u32(), 581_869_302);
    assert_eq!(r.next_u32(), 3_890_346_734);
}

#[test]
fn math_functions_and_rnd_match_0474_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("p1_word_font_math_win_vectors.flat.tsv");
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
    let expected = int(get(&evidence, "p1_4_math_and_math3d.rnd_mt19937_seed5489_10_20"));
    assert_eq!(10 + (first % 11) as i64, expected);
    assert_eq!(int(get(&evidence, "p1_4_math_and_math3d.rnd_reversed_20_10")), expected);
    assert_eq!(int(get(&evidence, "p1_4_math_and_math3d.math3d_ret")), 0);
}
