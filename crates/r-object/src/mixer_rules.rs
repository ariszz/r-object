//! Sound rules for the mixer: how loud a placed Sound is, which ear hears it, how its pitch shifts, and how fast a gain may
//! change.
//!
//! The source of each rule is beside it. "Docs" is Roblox's public documentation at create.roblox.com/docs, read on
//! 2026-12-15. Units: studs, seconds, studs per second. Gains are linear factors, 1 = unchanged. Positions and axes are in
//! world space.

pub type Vec3 = [f64; 3];

/// A frame: where it is, and its right axis as Roblox's CFrame names it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub position: Vec3,
    pub right: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollOffMode {
    Inverse,
    Linear,
    LinearSquare,
    InverseTapered,
}

/// The gain of a placed Sound at `distance` from the listener.
///
/// Up to `min_distance` it is 1, from `max_distance` on it is 0, and between them, with `s` = `rolloff_scale`:
/// - Inverse: `min / (min + s * (distance - min))`
/// - Linear: `1 - s * (distance - min) / (max - min)`, never below 0
/// - LinearSquare: Linear squared
/// - InverseTapered: the lesser of Inverse and LinearSquare
///
/// Docs, RollOffMode, <https://create.roblox.com/docs/reference/engine/enums/RollOffMode>:
/// - Inverse: "Volume attenuates from RollOffMinDistance in an inverse manner [...] through RollOffMinDistance/distance."
///   With `s` = 1 the formula above is that.
/// - Linear: "Volume attenuates between RollOffMinDistance and RollOffMaxDistance with a linear relationship." The formula
///   printed there, (max / distance) / (max - min), isn't linear. The chart in the guide is, from 1 at the minimum to 0 at
///   the maximum, and (max - distance) / (max - min) draws it. <https://create.roblox.com/docs/sound/objects#rolloffmode>
/// - LinearSquare: "This is done through squaring Linear."
/// - InverseTapered: "This is done by taking the lesser of Inverse and LinearSquare."
///
/// The ends. Docs, Sound.RollOffMinDistance: the distance "at which a Sound [...] will begin to attenuate"
/// (<https://create.roblox.com/docs/reference/engine/classes/Sound>). The guide, on Inverse: "Once they reach the
/// RollOffMaxDistance, the audio falls silent."
///
/// The scale. Docs, SoundService.RolloffScale: the sound "will still start attenuating at a distance equal to
/// RollOffMinDistance, but the attenuation curve will be steeper or more gradual", and it "will still be inaudible past" the
/// maximum "regardless of the value" (<https://create.roblox.com/docs/reference/engine/classes/SoundService>). The page
/// gives no formula. Where the scale goes is from the OpenAL 1.1 Specification, sections 3.4.2 and 3.4.4, where
/// AL_ROLLOFF_FACTOR does this in the inverse and linear models
/// (<https://www.openal.org/documentation/openal-1.1-specification.pdf>).
///
/// r-engine's own choices, the documentation doesn't say: the maximum wins when it isn't above the minimum, so the gain is 1
/// before the maximum and 0 from it on; a negative scale or distance counts as 0.
pub fn attenuation(mode: RollOffMode, min_distance: f64, max_distance: f64, rolloff_scale: f64, distance: f64) -> f64 {
    let min = min_distance.max(0.0);
    let max = max_distance.max(0.0);
    let scale = rolloff_scale.max(0.0);
    let distance = distance.max(0.0);
    if distance >= max {
        return 0.0;
    }
    if distance <= min || scale == 0.0 {
        return 1.0;
    }
    // With a minimum of 0 the curve is 0 everywhere beyond it. Taken apart because the division could be 0 / 0.
    let inverse = || if min == 0.0 { 0.0 } else { min / (min + scale * (distance - min)) };
    let linear = || (1.0 - scale * ((distance - min) / (max - min))).max(0.0);
    match mode {
        RollOffMode::Inverse => inverse(),
        RollOffMode::Linear => linear(),
        RollOffMode::LinearSquare => linear() * linear(),
        RollOffMode::InverseTapered => inverse().min(linear() * linear()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channels {
    Mono,
    Stereo,
}

/// Gains from source channel to ear for a placed sound, `gains[ear][channel]`, ears left then right. A mono source uses
/// channel 0 only. `gain` is everything else that acts on the sound, attenuation included.
///
/// Each ear gets `gain` times its side of the panning law in `pan`. A stereo source is first mixed to mono, half of each
/// channel.
///
/// - One point. Docs: "Audio emits outward from the single attachment point or part center."
///   <https://create.roblox.com/docs/sound/objects>
/// - The listener. Docs, SoundService:SetListener: "the listener influences the volume and left/right balance of a playing
///   sound." <https://create.roblox.com/docs/reference/engine/classes/SoundService>
/// - Stereo to mono: `0.5 * (input.L + input.R)`, W3C Web Audio API, section 4.5, <https://www.w3.org/TR/webaudio/#down-mix>.
///
/// r-engine's own choices, the documentation doesn't say: the panning law, and that a stereo source at one point is mixed
/// to mono.
pub fn placed_gains(gain: f64, channels: Channels, emitter: Vec3, listener: &Frame) -> [[f64; 2]; 2] {
    pan(emitter, listener).map(|share| match channels {
        Channels::Mono => [gain * share, 0.0],
        Channels::Stereo => [gain * share * 0.5; 2],
    })
}

/// Gains from source channel to ear for a sound with no place, `gains[ear][channel]`.
///
/// Mono goes to both ears at `gain`. Stereo keeps its left channel in the left ear and its right channel in the right.
///
/// - No panning. Docs, for a Sound in SoundService or Workspace: "Volume and pan position remain the same regardless of the
///   user's sound listener position or rotation." <https://create.roblox.com/docs/sound/objects>
/// - r-engine's own choice, the documentation doesn't say: the channels go to the ears unchanged, with mono copied to both
///   as in the W3C Web Audio API, section 4.4, <https://www.w3.org/TR/webaudio/#UpMix-sub>.
pub fn flat_gains(gain: f64, channels: Channels) -> [[f64; 2]; 2] {
    match channels {
        Channels::Mono => [[gain, 0.0], [gain, 0.0]],
        Channels::Stereo => [[gain, 0.0], [0.0, gain]],
    }
}

/// Equal-power panning, (left, right). With `p` from -1 (fully left) to 1 (fully right), the ears get `sqrt((1 - p) / 2)`
/// and `sqrt((1 + p) / 2)`. The squares add up to 1, and each ear gets 0.707 when the source is in the middle.
///
/// Source: W3C Web Audio API, section `PannerNode "equalpower" Panning`, <https://www.w3.org/TR/webaudio/>. It takes the
/// cosine and sine of `(azimuth + 90) / 180` of a quarter turn. `p` is the sine of that azimuth, which gives the form above.
///
/// r-engine's own choices: `p` is the part of the direction along the listener's right axis, so a source straight above or
/// below is in the middle (the W3C version leaves height out); front and back sound alike, as in the W3C version; a source
/// at the listener is in the middle.
fn pan(emitter: Vec3, listener: &Frame) -> [f64; 2] {
    let p = match direction(listener.position, emitter) {
        Some(d) => (d[0] * listener.right[0] + d[1] * listener.right[1] + d[2] * listener.right[2]).clamp(-1.0, 1.0),
        None => 0.0,
    };
    [((1.0 - p) / 2.0).sqrt(), ((1.0 + p) / 2.0).sqrt()]
}

/// The unit vector from one point to another, None when they are the same point. Halving and scaling first keeps points
/// that are very far apart from overflowing.
fn direction(from: Vec3, to: Vec3) -> Option<Vec3> {
    let d: Vec3 = std::array::from_fn(|i| to[i] / 2.0 - from[i] / 2.0);
    let largest = d.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
    if largest == 0.0 {
        return None;
    }
    let d = d.map(|c| c / largest);
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    Some(d.map(|c| c / length))
}

/// Infinity, after an overflow, brought back to the largest number.
fn finite(x: f64) -> f64 {
    x.clamp(-f64::MAX, f64::MAX)
}

/// Velocity at `time` from sampled positions (time, position), in time order.
///
/// It is the change in position over the change in time between the sample at or before `time` and the next one. At the last
/// sample it is the velocity that led there. With fewer than two samples, or at a time outside them, it is 0.
///
/// Source: average velocity is displacement over elapsed time, OpenStax University Physics Volume 1, section 3.1,
/// <https://openstax.org/books/university-physics-volume-1/pages/3-1-position-displacement-and-average-velocity>.
///
/// r-engine's own choices, the documentation doesn't say: the two samples around `time` with no smoothing, and no motion
/// where no motion was recorded.
pub fn velocity(samples: &[(f64, Vec3)], time: f64) -> Vec3 {
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return [0.0; 3];
    };
    if time < first.0 || time > last.0 {
        return [0.0; 3];
    }
    // The first sample after `time`, or the first one at the last time when there is none after it. The sample before it
    // always has an earlier time, so samples that share a time never give a division by 0.
    let mut next = samples.partition_point(|s| s.0 <= time);
    if next == samples.len() {
        next = samples.partition_point(|s| s.0 < last.0);
    }
    if next == 0 {
        return [0.0; 3];
    }
    let ((t0, from), (t1, to)) = (samples[next - 1], samples[next]);
    let elapsed = finite(t1 - t0);
    std::array::from_fn(|i| finite(finite(to[i] - from[i]) / elapsed))
}

/// The speed of sound in air at 20 °C, in metres per second. OpenStax University Physics Volume 1, section 17.2: "at 20.0°C,
/// it is 343 m/s." <https://openstax.org/books/university-physics-volume-1/pages/17-2-speed-of-sound>
pub const SPEED_OF_SOUND: f64 = 343.0;

/// The highest speed towards or away from each other that `pitch` uses, as a part of the speed of sound.
///
/// r-engine's own choice, the documentation doesn't say what happens near the speed of sound. With 0.6 the factor stays
/// between 1/4 and 4, two octaves down and up, and the formula is untouched below 0.6 times the speed of sound.
pub const DOPPLER_LIMIT: f64 = 0.6;

/// The factor on a Sound's playback speed. `doppler_scale` and `distance_factor` are SoundService's.
///
/// `(1 - l) / (1 - e)`. `l` and `e` are the speeds of the listener and of the emitter along the line from the emitter to the
/// listener, as parts of the speed of sound, times `doppler_scale`, each held to `DOPPLER_LIMIT` either way. The speed of
/// sound in studs per second is `SPEED_OF_SOUND * distance_factor`.
///
/// - The effect. Docs, Sound: "its frequency and pitch varies with the relative motion of whatever attachment or part it is
///   attached to." <https://create.roblox.com/docs/reference/engine/classes/Sound>
/// - The unit. Docs, SoundService.DistanceFactor: "The number of studs to be considered a meter [...] when simulating the
///   Doppler effect." <https://create.roblox.com/docs/reference/engine/classes/SoundService>
/// - The scale. Docs, SoundService.DopplerScale, same page: "Increasing DopplerScale exaggerates the impact of this effect,
///   whereas decreasing it minimizes it."
/// - The formula, with both moving: OpenStax University Physics Volume 1, equation 17.20,
///   <https://openstax.org/books/university-physics-volume-1/pages/17-7-the-doppler-effect>. Speeds taken along the line
///   between the two, and the scale as a factor on both speeds: OpenAL 1.1 Specification, section 3.5.2,
///   <https://www.openal.org/documentation/openal-1.1-specification.pdf>.
///
/// r-engine's own choices, the documentation doesn't say: the limit; no shift when the two are at the same point, when
/// `doppler_scale` is 0 or less, or when `distance_factor` is 0 or less.
pub fn pitch(
    doppler_scale: f64,
    distance_factor: f64,
    emitter: Vec3,
    emitter_velocity: Vec3,
    listener: Vec3,
    listener_velocity: Vec3,
) -> f64 {
    if doppler_scale <= 0.0 || distance_factor <= 0.0 {
        return 1.0;
    }
    let Some(towards_listener) = direction(emitter, listener) else {
        return 1.0;
    };
    let speed_of_sound = finite(SPEED_OF_SOUND * distance_factor);
    let part = |velocity: Vec3| {
        // Quartered so that the sum can't overflow.
        let quarter: f64 = (0..3).map(|i| velocity[i] / 4.0 * towards_listener[i]).sum();
        let part = finite(finite(quarter / speed_of_sound * 4.0) * doppler_scale);
        part.clamp(-DOPPLER_LIMIT, DOPPLER_LIMIT)
    };
    (1.0 - part(listener_velocity)) / (1.0 - part(emitter_velocity))
}

/// How long the mixer takes to reach a new gain, in seconds, in a straight line.
///
/// A jump in gain clicks. M. Puckette, The Theory and Technique of Electronic Music, section 1.5: "the amplitude control will
/// need between 0 and 30 milliseconds of "ramp" time"; the book's example in section 4.3.1 uses 5 ms. Read in the 2006 draft,
/// <https://musik-for.uol.de/elektronischemusik/Texte/MillerPukette2006-ElectronicMusic.pdf>.
///
/// r-engine's own choice, the documentation doesn't say: 10 ms, inside that range and shorter than the 16.7 ms between rows
/// recorded 60 times a second, so a ramp ends before the next one starts.
pub const GAIN_RAMP: f64 = 0.010;

#[cfg(test)]
mod tests {
    use super::*;
    use RollOffMode::*;

    const HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;
    const MODES: [RollOffMode; 4] = [Inverse, Linear, LinearSquare, InverseTapered];
    const EXTREMES: [f64; 7] = [-f64::MAX, -1e200, -1.0, 0.0, f64::MIN_POSITIVE, 1.0, f64::MAX];

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-12, "{a} is not {b}");
    }

    fn near_gains(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) {
        let same = a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 1e-12);
        assert!(same, "{a:?} is not {b:?}");
    }

    /// Looking along -Z with +X to the right, as an unturned CFrame does.
    fn unturned(position: Vec3) -> Frame {
        Frame { position, right: [1.0, 0.0, 0.0] }
    }

    /// Turned a quarter to the left: looking along -X, with -Z to the right.
    fn turned_left(position: Vec3) -> Frame {
        Frame { position, right: [0.0, 0.0, -1.0] }
    }

    /// The guide's chart has a minimum of 10 and a maximum of 100.
    fn chart(mode: RollOffMode, distance: f64) -> f64 {
        attenuation(mode, 10.0, 100.0, 1.0, distance)
    }

    #[test]
    fn full_gain_up_to_the_minimum_and_silence_from_the_maximum() {
        for mode in MODES {
            for scale in [0.0, 0.25, 1.0, 5.0] {
                for distance in [0.0, 5.0, 10.0] {
                    assert_eq!(attenuation(mode, 10.0, 100.0, scale, distance), 1.0, "{mode:?}");
                }
                for distance in [100.0, 100.001, 1e6] {
                    assert_eq!(attenuation(mode, 10.0, 100.0, scale, distance), 0.0, "{mode:?}");
                }
            }
        }
    }

    #[test]
    fn the_curves_between_follow_the_documented_chart() {
        // Inverse: 10 / distance.
        near(chart(Inverse, 20.0), 0.5);
        near(chart(Inverse, 40.0), 0.25);
        near(chart(Inverse, 99.0), 10.0 / 99.0);
        // Linear: half way between 10 and 100 is 55.
        near(chart(Linear, 55.0), 0.5);
        near(chart(Linear, 82.0), 0.2);
        near(chart(LinearSquare, 55.0), 0.25);
        near(chart(LinearSquare, 82.0), 0.04);
        // InverseTapered follows Inverse near the minimum and LinearSquare near the maximum.
        near(chart(InverseTapered, 20.0), 0.5);
        near(chart(InverseTapered, 82.0), 0.04);
    }

    #[test]
    fn gain_never_rises_with_distance() {
        for mode in MODES {
            for scale in [0.0, 0.3, 1.0, 4.0] {
                let mut before = 1.0;
                for step in 0..=240 {
                    let gain = attenuation(mode, 10.0, 100.0, scale, step as f64 * 0.5);
                    assert!((0.0..=before).contains(&gain), "{mode:?} {scale} {step}");
                    before = gain;
                }
            }
        }
    }

    #[test]
    fn the_maximum_wins_over_a_minimum_at_or_above_it() {
        for mode in MODES {
            for min in [20.0, 50.0] {
                assert_eq!(attenuation(mode, min, 20.0, 1.0, 0.0), 1.0);
                assert_eq!(attenuation(mode, min, 20.0, 1.0, 19.9), 1.0);
                assert_eq!(attenuation(mode, min, 20.0, 1.0, 20.0), 0.0);
                assert_eq!(attenuation(mode, min, 20.0, 1.0, 30.0), 0.0);
            }
        }
    }

    #[test]
    fn the_scale_changes_how_steep_the_curve_is() {
        // 10 / (10 + 2 * 10) and 10 / (10 + 0.5 * 10).
        near(attenuation(Inverse, 10.0, 100.0, 2.0, 20.0), 1.0 / 3.0);
        near(attenuation(Inverse, 10.0, 100.0, 0.5, 20.0), 2.0 / 3.0);
        near(attenuation(Linear, 10.0, 100.0, 2.0, 32.5), 0.5);
        near(attenuation(Linear, 10.0, 100.0, 0.5, 55.0), 0.75);
        near(attenuation(LinearSquare, 10.0, 100.0, 2.0, 32.5), 0.25);
        // Twice as steep reaches 0 half way.
        assert_eq!(attenuation(Linear, 10.0, 100.0, 2.0, 60.0), 0.0);
        for mode in MODES {
            let at = |scale| attenuation(mode, 10.0, 100.0, scale, 30.0);
            assert!(at(0.5) > at(1.0) && at(1.0) > at(2.0), "{mode:?}");
            assert_eq!(at(0.0), 1.0);
            assert_eq!(at(-1.0), 1.0);
        }
    }

    #[test]
    fn attenuation_stays_finite() {
        for mode in MODES {
            for min in EXTREMES {
                for max in EXTREMES {
                    for scale in EXTREMES {
                        for distance in EXTREMES {
                            let gain = attenuation(mode, min, max, scale, distance);
                            assert!((0.0..=1.0).contains(&gain), "{mode:?} {min} {max} {scale} {distance}: {gain}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn placed_mono_goes_to_the_ear_on_its_side() {
        let at = [10.0, 5.0, -3.0];
        let listener = unturned(at);
        let from = |x: f64, y: f64, z: f64| {
            placed_gains(1.0, Channels::Mono, [at[0] + x, at[1] + y, at[2] + z], &listener)
        };
        near_gains(from(4.0, 0.0, 0.0), [[0.0, 0.0], [1.0, 0.0]]);
        near_gains(from(-4.0, 0.0, 0.0), [[1.0, 0.0], [0.0, 0.0]]);
        let (ahead, behind) = (from(0.0, 0.0, -4.0), from(0.0, 0.0, 4.0));
        let (above, below) = (from(0.0, 4.0, 0.0), from(0.0, -4.0, 0.0));
        for middle in [ahead, behind, above, below, from(0.0, 0.0, 0.0)] {
            near_gains(middle, [[HALF, 0.0], [HALF, 0.0]]);
        }
        // 45 degrees to the right: cosine and sine of 67.5 degrees by the W3C formula.
        let a = 67.5_f64.to_radians();
        near_gains(from(4.0, 0.0, -4.0), [[a.cos(), 0.0], [a.sin(), 0.0]]);
    }

    #[test]
    fn turning_the_listener_turns_the_ears() {
        let listener = turned_left([0.0; 3]);
        let from = |emitter| placed_gains(1.0, Channels::Mono, emitter, &listener);
        near_gains(from([4.0, 0.0, 0.0]), [[HALF, 0.0], [HALF, 0.0]]);
        near_gains(from([0.0, 0.0, -4.0]), [[0.0, 0.0], [1.0, 0.0]]);
        near_gains(from([0.0, 0.0, 4.0]), [[1.0, 0.0], [0.0, 0.0]]);
    }

    #[test]
    fn placed_stereo_is_the_mono_mix_at_the_same_place() {
        let listener = unturned([0.0; 3]);
        for emitter in [[0.0; 3], [4.0, 0.0, 0.0], [-4.0, 0.0, 0.0], [1.0, 2.0, 3.0], [0.0, -5.0, 0.0]] {
            let mono = placed_gains(0.8, Channels::Mono, emitter, &listener);
            let stereo = placed_gains(0.8, Channels::Stereo, emitter, &listener);
            near_gains(stereo, mono.map(|ear| [ear[0] / 2.0; 2]));
        }
    }

    #[test]
    fn gain_scales_every_path() {
        let listener = unturned([0.0; 3]);
        for channels in [Channels::Mono, Channels::Stereo] {
            let full = placed_gains(1.0, channels, [1.0, 2.0, 3.0], &listener);
            let half = placed_gains(0.5, channels, [1.0, 2.0, 3.0], &listener);
            near_gains(half, full.map(|ear| ear.map(|g| g / 2.0)));
            assert_eq!(placed_gains(0.0, channels, [1.0, 2.0, 3.0], &listener), [[0.0; 2]; 2]);
            assert_eq!(flat_gains(0.0, channels), [[0.0; 2]; 2]);
        }
    }

    #[test]
    fn flat_sounds_reach_the_ears_unchanged() {
        assert_eq!(flat_gains(1.0, Channels::Mono), [[1.0, 0.0], [1.0, 0.0]]);
        assert_eq!(flat_gains(1.0, Channels::Stereo), [[1.0, 0.0], [0.0, 1.0]]);
        assert_eq!(flat_gains(0.3, Channels::Mono), [[0.3, 0.0], [0.3, 0.0]]);
        assert_eq!(flat_gains(0.3, Channels::Stereo), [[0.3, 0.0], [0.0, 0.3]]);
    }

    #[test]
    fn channel_gains_stay_finite() {
        for channels in [Channels::Mono, Channels::Stereo] {
            for gain in EXTREMES {
                assert!(flat_gains(gain, channels).iter().flatten().all(|g| g.is_finite()));
                for a in EXTREMES {
                    for b in EXTREMES {
                        let gains = placed_gains(gain, channels, [a, b, a], &unturned([b, a, -a]));
                        assert!(gains.iter().flatten().all(|g| g.is_finite()), "{gains:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn too_few_samples_give_no_velocity() {
        assert_eq!(velocity(&[], 1.0), [0.0; 3]);
        for time in [0.0, 1.0, 2.0] {
            assert_eq!(velocity(&[(1.0, [5.0, 6.0, 7.0])], time), [0.0; 3]);
        }
    }

    #[test]
    fn steady_motion_gives_its_velocity_throughout() {
        let samples: Vec<_> = (0..=8).map(|i| i as f64 * 0.25).map(|t| (t, [4.0 * t, 1.0, -8.0 * t])).collect();
        for time in [0.0, 0.1, 0.25, 1.0, 1.99, 2.0] {
            assert_eq!(velocity(&samples, time), [4.0, 0.0, -8.0], "{time}");
        }
    }

    #[test]
    fn a_pause_has_no_velocity() {
        let samples = [(0.0, [0.0; 3]), (1.0, [3.0, 0.0, 0.0]), (2.0, [3.0, 0.0, 0.0]), (3.0, [9.0, 0.0, 0.0])];
        assert_eq!(velocity(&samples, 0.5), [3.0, 0.0, 0.0]);
        assert_eq!(velocity(&samples, 1.0), [0.0; 3]);
        assert_eq!(velocity(&samples, 1.5), [0.0; 3]);
        assert_eq!(velocity(&samples, 2.0), [6.0, 0.0, 0.0]);
    }

    #[test]
    fn nothing_moves_outside_the_samples() {
        let samples = [(1.0, [0.0; 3]), (2.0, [3.0, 0.0, 0.0])];
        assert_eq!(velocity(&samples, 0.9), [0.0; 3]);
        assert_eq!(velocity(&samples, 2.1), [0.0; 3]);
    }

    #[test]
    fn samples_at_the_same_time_are_safe() {
        let (a, b, c) = ([0.0; 3], [2.0, 0.0, 0.0], [4.0, 0.0, 0.0]);
        assert_eq!(velocity(&[(1.0, a), (1.0, b)], 1.0), [0.0; 3]);
        assert_eq!(velocity(&[(0.0, a), (1.0, b), (1.0, c)], 1.0), [2.0, 0.0, 0.0]);
        assert_eq!(velocity(&[(0.0, a), (0.0, b), (1.0, c)], 0.0), [2.0, 0.0, 0.0]);
    }

    #[test]
    fn velocity_stays_finite() {
        for a in EXTREMES {
            for b in EXTREMES {
                for (i, &t0) in EXTREMES.iter().enumerate() {
                    for &t1 in &EXTREMES[i..] {
                        for time in EXTREMES {
                            let v = velocity(&[(t0, [a, b, a]), (t1, [b, a, 0.0])], time);
                            assert!(v.iter().all(|c| c.is_finite()), "{v:?}");
                        }
                    }
                }
            }
        }
    }

    /// The speed of sound in studs per second at the default DistanceFactor.
    const C: f64 = SPEED_OF_SOUND * 3.33;

    /// The emitter at the origin and the listener 10 studs along +X, both moving along X.
    fn along(emitter: f64, listener: f64) -> f64 {
        pitch(1.0, 3.33, [0.0; 3], [emitter, 0.0, 0.0], [10.0, 0.0, 0.0], [listener, 0.0, 0.0])
    }

    #[test]
    fn no_motion_no_shift() {
        assert_eq!(along(0.0, 0.0), 1.0);
    }

    #[test]
    fn approaching_raises_and_leaving_lowers() {
        // A tenth of the speed of sound, by the textbook formula.
        near(along(0.1 * C, 0.0), 1.0 / 0.9);
        near(along(-0.1 * C, 0.0), 1.0 / 1.1);
        near(along(0.0, -0.1 * C), 1.1);
        near(along(0.0, 0.1 * C), 0.9);
        near(along(0.1 * C, -0.1 * C), 1.1 / 0.9);
    }

    #[test]
    fn moving_alike_gives_no_shift() {
        for speed in [0.1 * C, -0.5 * C, C, 3.0 * C] {
            assert_eq!(along(speed, speed), 1.0);
        }
    }

    #[test]
    fn moving_sideways_gives_no_shift() {
        let sideways = [0.0, 200.0, -300.0];
        assert_eq!(pitch(1.0, 3.33, [0.0; 3], sideways, [10.0, 0.0, 0.0], [0.0; 3]), 1.0);
        assert_eq!(pitch(1.0, 3.33, [0.0; 3], [0.0; 3], [10.0, 0.0, 0.0], sideways), 1.0);
    }

    #[test]
    fn near_and_above_the_speed_of_sound_the_shift_stops_growing() {
        for speed in [0.6, 0.99, 1.0, 1.01, 50.0] {
            near(along(speed * C, 0.0), 2.5);
            near(along(0.0, -speed * C), 1.6);
            near(along(-speed * C, 0.0), 1.0 / 1.6);
            near(along(0.0, speed * C), 0.4);
            near(along(speed * C, -speed * C), 4.0);
            near(along(-speed * C, speed * C), 0.25);
        }
    }

    #[test]
    fn the_settings_scale_the_effect() {
        let at = |scale, factor| pitch(scale, factor, [0.0; 3], [100.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0; 3]);
        assert_eq!(at(0.0, 3.33), 1.0);
        assert_eq!(at(-1.0, 3.33), 1.0);
        assert_eq!(at(1.0, 0.0), 1.0);
        near(at(2.0, 3.33), 1.0 / (1.0 - 200.0 / C));
        assert!(at(2.0, 3.33) > at(1.0, 3.33) && at(1.0, 3.33) > at(0.5, 3.33));
        // A greater DistanceFactor needs more speed for the same shift: twice the factor, half the effect.
        near(at(1.0, 6.66), at(0.5, 3.33));
    }

    #[test]
    fn at_the_same_point_there_is_no_shift() {
        assert_eq!(pitch(1.0, 3.33, [1.0; 3], [50.0, 0.0, 0.0], [1.0; 3], [0.0; 3]), 1.0);
    }

    #[test]
    fn pitch_stays_finite_and_within_two_octaves() {
        for a in EXTREMES {
            for b in EXTREMES {
                for scale in EXTREMES {
                    for factor in EXTREMES {
                        for other in EXTREMES {
                            let shift = pitch(scale, factor, [a, b, other], [b, a, b], [other, a, b], [a, other, a]);
                            assert!((0.2499..4.0001).contains(&shift), "{shift}");
                        }
                    }
                }
            }
        }
    }

    // A ramp ends before the next row of a log recorded 60 times a second. Checked when the tests compile.
    const _: () = assert!(GAIN_RAMP > 0.0 && GAIN_RAMP < 1.0 / 60.0);
}
