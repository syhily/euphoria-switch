use yu_host_switch::audio_ring::SpscRing;

#[test]
fn ring_preserves_samples_across_wrap_and_fills_underrun_with_silence() {
    let ring = SpscRing::new(1024);
    let first = (0..900).map(|value| value as f32).collect::<Vec<_>>();
    assert_eq!(ring.push(&first), first.len());
    let mut consumed = [0.0; 800];
    assert_eq!(ring.pop_into(&mut consumed), consumed.len());
    assert_eq!(consumed, first[..800]);

    let second = (900..1400).map(|value| value as f32).collect::<Vec<_>>();
    assert_eq!(ring.push(&second), second.len());
    let mut wrapped = [0.0; 700];
    assert_eq!(ring.pop_into(&mut wrapped), 600);
    assert_eq!(&wrapped[..100], &first[800..]);
    assert_eq!(&wrapped[100..600], &second);
    assert!(wrapped[600..].iter().all(|sample| *sample == 0.0));
    assert_eq!(ring.level(), 0);

    ring.push(&[1.0, 2.0, 3.0]);
    ring.discard_all();
    assert_eq!(ring.level(), 0);
    let mut discarded = [1.0; 3];
    assert_eq!(ring.pop_into(&mut discarded), 0);
    assert_eq!(discarded, [0.0; 3]);
}
