//! Deterministic keyframe sampling in local slide time.

use crate::model::{Easing, Element, Keyframe, Transform};

/// Samples a transform at `time`, measured in seconds from the start of a
/// slide.
///
/// An empty keyframe slice uses `base`. Otherwise the first and last keyed
/// transforms hold outside the keyed range. Each segment uses the easing of
/// its chronologically earlier keyframe; smoothstep is `t * t * (3 - 2 * t)`.
/// Returned opacity is always clamped to `0..=1`.
///
/// Keyframes may be supplied in any order. If duplicate times are supplied,
/// the first keyframe with that time in slice order wins. Project validation
/// rejects duplicate and out-of-order times for authored documents. A NaN
/// sampling time is treated as zero; infinities select the appropriate hold.
pub fn sample_keyframes(base: Transform, keyframes: &[Keyframe], time: f32) -> Transform {
    if keyframes.is_empty() {
        return base.opacity_clamped();
    }
    let time = if time.is_nan() { 0.0 } else { time };

    // Find chronological endpoints without allocating or requiring sorted
    // input. Strict comparisons make the first duplicate win deterministically.
    let mut first = 0;
    let mut last = 0;
    for index in 1..keyframes.len() {
        if keyframes[index].time < keyframes[first].time {
            first = index;
        }
        if keyframes[index].time > keyframes[last].time {
            last = index;
        }
    }

    if time <= keyframes[first].time {
        return keyframes[first].transform.opacity_clamped();
    }
    if time >= keyframes[last].time {
        return keyframes[last].transform.opacity_clamped();
    }

    // Find the closest key on either side. Project validation normally makes
    // this a simple sorted-slice lookup, but handling arbitrary order here
    // keeps this public helper deterministic for programmatically built data.
    let mut before = first;
    let mut after = last;
    for (index, keyframe) in keyframes.iter().enumerate() {
        if keyframe.time == time {
            return keyframe.transform.opacity_clamped();
        }
        if keyframe.time < time && keyframe.time > keyframes[before].time {
            before = index;
        }
        if keyframe.time > time && keyframe.time < keyframes[after].time {
            after = index;
        }
    }

    let start = keyframes[before];
    let end = keyframes[after];
    let span = end.time - start.time;
    if !span.is_finite() || span <= 0.0 {
        // Authored projects cannot reach this branch because times are finite
        // and strictly increasing. It gives malformed programmatic input a
        // safe, deterministic endpoint result rather than dividing by zero.
        return end.transform.opacity_clamped();
    }

    let t = ((time - start.time) / span).clamp(0.0, 1.0);
    let eased = match start.easing {
        Easing::Linear => t,
        Easing::SmoothStep => t * t * (3.0 - 2.0 * t),
    };
    start
        .transform
        .interpolate(&end.transform, eased)
        .opacity_clamped()
}

/// Samples an element's base transform and keyframes at local slide `time`.
pub fn sample_transform(element: &Element, time: f32) -> Transform {
    sample_keyframes(element.transform, &element.keyframes, time)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Color, ElementKind};

    fn transform(x: f32) -> Transform {
        Transform::new(x, x * 2.0, 100.0, 80.0)
    }

    fn key(time: f32, x: f32, easing: Easing) -> Keyframe {
        Keyframe::new(time, transform(x), easing)
    }

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "{a} != {b}");
    }

    #[test]
    fn empty_keyframes_use_base_and_clamp_opacity() {
        let base = transform(12.0);
        assert_eq!(sample_keyframes(base, &[], 100.0), base);

        let invalid_opacity = Transform {
            opacity: 3.0,
            ..base
        };
        let sampled = sample_keyframes(invalid_opacity, &[], 0.0);
        close(sampled.x, base.x);
        close(sampled.opacity, 1.0);
    }

    #[test]
    fn endpoints_and_exact_keys_hold() {
        let keys = vec![
            key(1.0, 10.0, Easing::Linear),
            key(2.0, 20.0, Easing::SmoothStep),
            key(4.0, 40.0, Easing::Linear),
        ];
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, -5.0),
            keys[0].transform
        );
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, 1.0),
            keys[0].transform
        );
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, 2.0),
            keys[1].transform
        );
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, 4.0),
            keys[2].transform
        );
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, 50.0),
            keys[2].transform
        );
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, f32::INFINITY),
            keys[2].transform
        );
        assert_eq!(
            sample_keyframes(transform(0.0), &keys, f32::NEG_INFINITY),
            keys[0].transform
        );
    }

    #[test]
    fn linear_segment_interpolates_every_transform_field() {
        let mut start = transform(0.0);
        start.rotation = 10.0;
        start.opacity = 0.2;
        let mut end = transform(100.0);
        end.width = 300.0;
        end.height = 200.0;
        end.rotation = 110.0;
        end.opacity = 0.8;
        let keys = vec![
            Keyframe::new(0.0, start, Easing::Linear),
            Keyframe::new(2.0, end, Easing::Linear),
        ];
        let sampled = sample_keyframes(transform(999.0), &keys, 0.5);
        close(sampled.x, 25.0);
        close(sampled.y, 50.0);
        close(sampled.width, 150.0);
        close(sampled.height, 110.0);
        close(sampled.rotation, 35.0);
        close(sampled.opacity, 0.35);
    }

    #[test]
    fn earlier_key_controls_easing_and_smoothstep_formula() {
        let keys = vec![
            key(0.0, 0.0, Easing::SmoothStep),
            key(1.0, 10.0, Easing::Linear),
            key(2.0, 20.0, Easing::Linear),
        ];
        // At t = 0.25, smoothstep is 0.25² * (3 - 2 * 0.25) = 0.15625.
        close(sample_keyframes(transform(0.0), &keys, 0.25).x, 1.5625);
        // The second segment is linear because its earlier key uses Linear.
        close(sample_keyframes(transform(0.0), &keys, 1.25).x, 12.5);
    }

    #[test]
    fn chronological_neighbors_are_used_for_unsorted_input() {
        let keys = vec![
            key(2.0, 20.0, Easing::Linear),
            key(0.0, 0.0, Easing::Linear),
            key(1.0, 10.0, Easing::Linear),
        ];
        close(sample_keyframes(transform(0.0), &keys, 0.5).x, 5.0);
        close(sample_keyframes(transform(0.0), &keys, 1.5).x, 15.0);
        close(sample_keyframes(transform(0.0), &keys, -1.0).x, 0.0);
        close(sample_keyframes(transform(0.0), &keys, 3.0).x, 20.0);
    }

    #[test]
    fn opacity_is_clamped_at_endpoints_and_during_interpolation() {
        let mut low = transform(0.0);
        low.opacity = -1.0;
        let mut high = transform(10.0);
        high.opacity = 2.0;
        let keys = vec![
            Keyframe::new(0.0, low, Easing::Linear),
            Keyframe::new(1.0, high, Easing::Linear),
        ];
        close(sample_keyframes(transform(0.0), &keys, -1.0).opacity, 0.0);
        close(sample_keyframes(transform(0.0), &keys, 0.25).opacity, 0.0);
        close(sample_keyframes(transform(0.0), &keys, 0.75).opacity, 1.0);
        close(sample_keyframes(transform(0.0), &keys, 2.0).opacity, 1.0);
    }

    #[test]
    fn nan_time_is_deterministic() {
        let keys = vec![key(0.0, 50.0, Easing::Linear)];
        assert_eq!(
            sample_keyframes(transform(10.0), &keys, f32::NAN),
            keys[0].transform
        );
    }

    #[test]
    fn sample_transform_uses_element_base_and_keys() {
        let base = transform(5.0);
        let mut element = Element::new(1, "Animated", ElementKind::Rectangle, Color::WHITE, base);
        assert_eq!(sample_transform(&element, 0.0), base);

        element.keyframes = vec![
            key(0.0, 20.0, Easing::Linear),
            key(1.0, 40.0, Easing::Linear),
        ];
        close(sample_transform(&element, 0.5).x, 30.0);
    }
}
