//! From values to places on an axis.

/// The range of a value axis and its steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub major: f64,
    pub minor: f64,
    /// Base of a logarithmic axis.
    pub log: Option<f64>,
}

/// What a file says about the range.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fixed {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<f64>,
    pub minor: Option<f64>,
    pub log: Option<f64>,
}

/// More steps than this cannot be seen.
const MOST_STEPS: f64 = 1000.0;

/// 1, 2 or 5 with zeros, at least `value`.
fn nice(value: f64) -> f64 {
    let power = 10f64.powf(value.log10().floor());
    let share = value / power;
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().find(|step| share <= step * (1.0 + 1e-9)).unwrap_or(10.0);
    step * power
}

/// Without the noise in the last digits that 6 × 0.2 leaves.
fn clean(value: f64) -> f64 {
    format!("{value:.12e}").parse().unwrap_or(value)
}

impl Scale {
    /// The range that Office chooses for values from `low` to `high`, with no
    /// more than `steps` steps.
    pub fn new(low: f64, high: f64, steps: f64, fixed: Fixed) -> Self {
        let sane = |value: Option<f64>| value.filter(|v| v.is_finite() && v.abs() < 1e300);
        let fixed = Fixed { min: sane(fixed.min), max: sane(fixed.max), major: sane(fixed.major), ..fixed };
        let (mut low, mut high) = if low <= high && low.is_finite() && high.is_finite() { (low, high) } else { (0.0, 1.0) };
        (low, high) = (low.clamp(-1e290, 1e290), high.clamp(-1e290, 1e290));
        if let Some(base) = fixed.log.filter(|base| *base > 1.0 && base.is_finite()) {
            return Self::logarithmic(low, high, base, fixed);
        }
        if low == high {
            // A single value: the axis begins at 0.
            (low, high) = if low == 0.0 { (0.0, 1.0) } else { (low.min(0.0), high.max(0.0)) };
        }
        let spread = high - low;
        // Far from 0, the axis need not begin there.
        let from_zero = low >= 0.0 && spread > high / 6.0;
        let to_zero = high <= 0.0 && spread > -low / 6.0;
        let wide_min = if from_zero { 0.0 } else if low >= 0.0 { (low - spread / 2.0).max(0.0) } else { low - spread * 0.05 };
        let wide_max = if to_zero { 0.0 } else if high <= 0.0 { (high + spread / 2.0).min(0.0) } else { high + spread * 0.05 };
        let (from, to) = (fixed.min.unwrap_or(wide_min), fixed.max.unwrap_or(wide_max));
        let (from, to) = if to > from { (from, to) } else { (from, from + 1.0) };
        let major = fixed.major.filter(|step| *step > 0.0 && (to - from) / step <= MOST_STEPS);
        let major = major.unwrap_or_else(|| {
            // Round again: going out to whole steps may need one more of them.
            let step = nice((to - from) / steps.max(1.0));
            let outer = |step: f64| ((to / step).ceil() - (from / step).floor()) / steps.max(1.0);
            if fixed.min.is_none() && fixed.max.is_none() && outer(step) > 1.0 + 1e-9 { nice(step * 1.01) } else { step }
        });
        let min = fixed.min.unwrap_or_else(|| clean((from / major + 1e-9).floor() * major));
        let max = fixed.max.unwrap_or_else(|| clean((to / major - 1e-9).ceil() * major));
        let max = if max > min { max } else { min + major };
        let minor = fixed.minor.filter(|step| *step > 0.0 && (max - min) / step <= MOST_STEPS);
        Self { min, max, major, minor: minor.unwrap_or(major / 5.0), log: None }
    }

    fn logarithmic(low: f64, high: f64, base: f64, fixed: Fixed) -> Self {
        let power = |value: f64| value.max(1e-300).log(base);
        let low = if low > 0.0 { low } else { 1.0 };
        let min = fixed.min.filter(|min| *min > 0.0).unwrap_or_else(|| base.powf((power(low) + 1e-9).floor()));
        let max = fixed.max.filter(|max| *max > min).unwrap_or_else(|| base.powf((power(high.max(low)) - 1e-9).ceil()));
        let max = if max > min { max } else { min * base };
        Self { min, max, major: base, minor: base, log: Some(base) }
    }

    /// Where a value is between start (0) and end (1) of the axis.
    pub fn share(&self, value: f64) -> f32 {
        let share = match self.log {
            Some(base) => {
                let at = |v: f64| v.max(f64::MIN_POSITIVE).log(base);
                (at(value) - at(self.min)) / (at(self.max) - at(self.min))
            }
            None => (value - self.min) / (self.max - self.min),
        };
        if share.is_finite() { share.clamp(-100.0, 100.0) as f32 } else { 0.0 }
    }

    /// The values with a label and a grid line.
    pub fn steps(&self) -> Vec<f64> {
        if let Some(base) = self.log {
            let first = self.min.log(base).round() as i32;
            let count = ((self.max / self.min).log(base).round() as i32).clamp(0, 400);
            return (0..=count).map(|i| base.powi(first + i)).collect();
        }
        self.multiples(self.major)
    }

    pub fn minor_steps(&self) -> Vec<f64> {
        if self.log.is_some() { Vec::new() } else { self.multiples(self.minor) }
    }

    fn multiples(&self, step: f64) -> Vec<f64> {
        let count = ((self.max - self.min) / step + 1e-6).floor().clamp(0.0, MOST_STEPS) as u32;
        (0..=count)
            .map(|i| clean(self.min + step * f64::from(i)))
            .map(|value| if value.abs() < step * 1e-6 { 0.0 } else { value })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto(low: f64, high: f64) -> (f64, f64, f64) {
        let scale = Scale::new(low, high, 8.0, Fixed::default());
        (scale.min, scale.max, scale.major)
    }

    #[test]
    fn ranges_end_at_round_numbers() {
        assert_eq!(auto(1.8, 5.0), (0.0, 6.0, 1.0));
        assert_eq!(auto(0.0, 100.0), (0.0, 120.0, 20.0));
        assert_eq!(auto(-30.0, 45.0), (-40.0, 60.0, 20.0));
        assert_eq!(auto(-5.0, -1.0), (-6.0, 0.0, 1.0));
        assert_eq!(auto(7.0, 7.0), (0.0, 8.0, 1.0));
        assert_eq!(auto(0.0, 0.0), (0.0, 1.2, 0.2));
        let steps = Scale::new(0.0, 0.0, 8.0, Fixed::default()).steps();
        assert_eq!(steps, [0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 1.2]);
        // Values that differ little do not start at 0.
        let (min, max, _) = auto(95.0, 98.0);
        assert!(min > 90.0 && max < 101.0);
    }

    #[test]
    fn a_file_may_fix_the_range() {
        let scale = Scale::new(3.0, 8.0, 8.0, Fixed { min: Some(2.0), max: Some(10.0), major: Some(4.0), ..Fixed::default() });
        assert_eq!(scale.steps(), [2.0, 6.0, 10.0]);
        assert_eq!(scale.share(6.0), 0.5);
        // Steps that nobody could count are not taken.
        let scale = Scale::new(0.0, 1e9, 8.0, Fixed { major: Some(0.001), ..Fixed::default() });
        assert!(scale.steps().len() < 12);
    }

    #[test]
    fn logarithmic_axes_go_in_powers() {
        let scale = Scale::new(3.0, 5000.0, 8.0, Fixed { log: Some(10.0), ..Fixed::default() });
        assert_eq!(scale.steps(), [1.0, 10.0, 100.0, 1000.0, 10000.0]);
        assert!((scale.share(100.0) - 0.5).abs() < 1e-6);
        assert!(scale.share(-5.0) <= 0.0);
    }

    #[test]
    fn odd_numbers_do_no_harm() {
        for low in [f64::NAN, f64::INFINITY, -1e308, 1e-320, 0.0, 5.0] {
            for high in [f64::NAN, f64::NEG_INFINITY, 1e308, 1e-320, 5.0] {
                for fixed in [
                    Fixed::default(),
                    Fixed { min: Some(f64::NAN), max: Some(-1e308), major: Some(-1.0), minor: Some(0.0), log: None },
                    Fixed { log: Some(1e300), min: Some(-1.0), ..Fixed::default() },
                ] {
                    let scale = Scale::new(low, high, 5.0, fixed);
                    assert!(scale.max > scale.min, "{low} {high} {fixed:?} {scale:?}");
                    assert!(scale.steps().len() <= 1001 && scale.minor_steps().len() <= 1001);
                    assert!(scale.share(3.0).is_finite());
                }
            }
        }
    }
}
