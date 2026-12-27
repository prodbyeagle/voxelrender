use super::*;

#[test]
fn a_slower_sun_is_looked_at_less_often() {
    let settled = |stay| (0..4).fold(SUN_PACES.0, |pace, _| sun_pace(stay, pace));
    assert_eq!(settled(0), 4);
    assert_eq!(settled(20), 4);
    assert_eq!(settled(45), 8);
    assert_eq!(settled(80), 16);
    assert_eq!(settled(u32::MAX), 16);
}

#[test]
fn uneven_frames_do_not_change_the_pace() {
    // Around the point where it goes from 8 to 16.
    for stay in [66, 70, 65, 75] {
        assert_eq!(sun_pace(stay, 8), 8);
        assert_eq!(sun_pace(stay, 16), 16);
    }
    assert_eq!(sun_pace(63, 16), 8, "a faster sun is followed at once");
}
