//! Market-anchored rate-to-price curve (MPE-397): generates a full
//! rate x lock-term price ladder off a par anchor using a piecewise step
//! table — the per-step point values a trader would read off a real sheet.
//!
//! Secondary-market mechanics the table encodes: buying the rate down gets
//! progressively more expensive per step (convex below par), while the
//! lender credit for taking a higher rate diminishes per step (concave
//! above par) because higher-rate loans prepay faster. Prices cap at
//! `price_cap` since investors stop paying premium past that point.
//!
//! Pure module: no I/O, no clock, no randomness. The same inputs always
//! produce the same ladder — the engine-path idempotency invariant depends
//! on it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::rules::rate_sheet::rate_key;

/// One lock term's price carry relative to the baseline term.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LockTermSpread {
    pub days: u32,
    /// Price adjustment vs the baseline term, e.g. +0.125 for a 15-day lock
    /// (shorter carry is worth more) or -0.250 for 60-day.
    pub spread: f64,
}

/// Piecewise step-table curve configuration.
///
/// `buydown_steps[i]` is the cost in points of the (i+1)-th ladder step
/// below par; `rebate_steps[i]` the credit in points for the (i+1)-th step
/// above par. Steps beyond the table length reuse the last entry, so a
/// short table still covers the whole ladder.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CurveConfig {
    /// Ladder step in rate, always 0.125 on real sheets.
    pub step: f64,
    /// How far either side of par the ladder reaches, in rate.
    pub range: f64,
    /// Cost per step below par, nearest step first. Increasing values
    /// encode the convex buydown.
    pub buydown_steps: Vec<f64>,
    /// Credit per step above par, nearest step first. Decreasing values
    /// encode the diminishing rebate.
    pub rebate_steps: Vec<f64>,
    /// Prices never exceed this cap, however high the rate climbs.
    pub price_cap: f64,
    /// Lock terms offered; exactly one must have spread 0.0 (the baseline).
    pub lock_terms: Vec<LockTermSpread>,
}

impl Default for CurveConfig {
    /// Calibrated to the megaplan examples: at par 6.500 with zero margin,
    /// 6.375 prices 99.600, 6.250 prices 99.150, 6.625 prices 100.325 and
    /// 6.750 prices 100.600.
    fn default() -> Self {
        Self {
            step: 0.125,
            range: 1.5,
            buydown_steps: vec![
                0.40, 0.45, 0.45, 0.50, 0.50, 0.50, 0.50, 0.55, 0.55, 0.55, 0.55, 0.55,
            ],
            rebate_steps: vec![
                0.325, 0.275, 0.25, 0.225, 0.20, 0.175, 0.15, 0.125, 0.10, 0.10, 0.10, 0.10,
            ],
            price_cap: 103.5,
            lock_terms: vec![
                LockTermSpread {
                    days: 15,
                    spread: 0.125,
                },
                LockTermSpread {
                    days: 30,
                    spread: 0.0,
                },
                LockTermSpread {
                    days: 45,
                    spread: -0.125,
                },
                LockTermSpread {
                    days: 60,
                    spread: -0.25,
                },
            ],
        }
    }
}

impl CurveConfig {
    /// Structural validation — the generator assumes these hold rather
    /// than re-checking per cell.
    pub fn validate(&self) -> Result<(), String> {
        if !(0.0..1.0).contains(&self.step) || self.step <= 0.0 {
            return Err(format!("step must be in (0, 1): {}", self.step));
        }
        if self.range <= 0.0 || !self.range.is_finite() {
            return Err(format!("range must be positive and finite: {}", self.range));
        }
        if self.buydown_steps.is_empty() || self.rebate_steps.is_empty() {
            return Err("step tables must be non-empty".into());
        }
        for v in self.buydown_steps.iter().chain(self.rebate_steps.iter()) {
            if !v.is_finite() || *v < 0.0 {
                return Err(format!("step values must be non-negative and finite: {v}"));
            }
        }
        if self.lock_terms.is_empty() {
            return Err("lockTerms must be non-empty".into());
        }
        if self.lock_terms.iter().filter(|t| t.spread == 0.0).count() != 1 {
            return Err("exactly one lock term must be the zero-spread baseline".into());
        }
        for t in &self.lock_terms {
            if t.days == 0 {
                return Err("lock term days must be positive".into());
            }
        }
        if self.price_cap <= 100.0 || !self.price_cap.is_finite() {
            return Err(format!(
                "priceCap must be finite and above 100: {}",
                self.price_cap
            ));
        }
        Ok(())
    }

    fn step_value(&self, table: &[f64], index: usize) -> f64 {
        table[index.min(table.len() - 1)]
    }

    /// Signed cumulative price offset for a rate `steps` ladder-steps away
    /// from par (positive = above par), linearly interpolated across the
    /// fractional first/last step so off-grid par anchors price correctly.
    fn offset(&self, steps: f64) -> f64 {
        let (table, sign) = if steps >= 0.0 {
            (&self.rebate_steps, 1.0)
        } else {
            (&self.buydown_steps, -1.0)
        };
        let mut remaining = steps.abs();
        let mut total = 0.0;
        let mut index = 0;
        while remaining > 0.0 {
            let portion = remaining.min(1.0);
            total += portion * self.step_value(table, index);
            remaining -= portion;
            index += 1;
        }
        sign * total
    }
}

/// Generates a rate sheet spec JSON ladder anchored at `par_rate` (the
/// product's resolved index/derived rate). Rates snap to the absolute
/// eighths grid within `par ± range`; the par anchor itself prices at
/// exactly 100 at the baseline lock term before margin. `margin` points
/// are subtracted uniformly from every cell.
///
/// Output shape matches `RateSheetSpec`: ascending rates, lock terms in
/// config order, fully populated prices (every rate offered at every
/// term). Prices round to 3 decimals — standard sheet precision.
pub fn generate_ladder(par_rate: f64, margin: f64, config: &CurveConfig) -> Result<Value, String> {
    config.validate()?;
    if !par_rate.is_finite() || par_rate <= 0.0 {
        return Err(format!("par rate must be positive and finite: {par_rate}"));
    }
    if !margin.is_finite() {
        return Err(format!("margin must be finite: {margin}"));
    }

    let step = config.step;
    let lo = ((par_rate - config.range) / step).ceil() as i64;
    let hi = ((par_rate + config.range) / step).floor() as i64;
    if lo >= hi {
        return Err(format!(
            "par {par_rate} with range {} produces an empty ladder",
            config.range
        ));
    }

    // Snap to 6 decimals to kill float dust like 6.124999999999 — far
    // inside the 0.125 grid spacing.
    let rates: Vec<f64> = (lo..=hi)
        .map(|i| ((i as f64) * step * 1e6).round() / 1e6)
        .collect();

    let mut prices = Map::new();
    for &rate in &rates {
        let steps = (rate - par_rate) / step;
        let base = 100.0 + config.offset(steps);
        for term in &config.lock_terms {
            let price = round3((base + term.spread - margin).min(config.price_cap));
            prices.insert(format!("{}:{}", rate_key(rate), term.days), json!(price));
        }
    }

    Ok(json!({
        "rates": rates,
        "lockTerms": config.lock_terms.iter().map(|t| t.days).collect::<Vec<_>>(),
        "prices": prices,
    }))
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::rate_sheet::RateSheetSpec;

    fn ladder_at(par: f64, margin: f64) -> Value {
        generate_ladder(par, margin, &CurveConfig::default()).expect("default config is valid")
    }

    fn price(spec: &Value, rate: f64, term: u32) -> f64 {
        spec["prices"][format!("{}:{}", rate_key(rate), term)]
            .as_f64()
            .unwrap_or_else(|| panic!("no price at {rate}:{term}"))
    }

    fn rates_of(spec: &Value) -> Vec<f64> {
        spec["rates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    }

    #[test]
    fn par_anchor_is_exactly_100_before_margin() {
        let spec = ladder_at(6.5, 0.0);
        assert_eq!(price(&spec, 6.5, 30), 100.0);
    }

    #[test]
    fn calibration_matches_megaplan_examples() {
        let spec = ladder_at(6.5, 0.0);
        assert!((price(&spec, 6.375, 30) - 99.6).abs() < 0.001);
        assert!((price(&spec, 6.25, 30) - 99.15).abs() < 0.001);
        assert!((price(&spec, 6.625, 30) - 100.325).abs() < 0.001);
        assert!((price(&spec, 6.75, 30) - 100.6).abs() < 0.001);
    }

    #[test]
    fn ladder_spans_par_plus_minus_range_in_eighths() {
        let spec = ladder_at(6.5, 0.0);
        let rates = rates_of(&spec);
        assert_eq!(rates.len(), 25);
        assert_eq!(rates.first(), Some(&5.0));
        assert_eq!(rates.last(), Some(&8.0));
        for w in rates.windows(2) {
            assert!((w[1] - w[0] - 0.125).abs() < 1e-9, "grid steps by eighths");
        }
    }

    #[test]
    fn prices_increase_monotonically_with_rate() {
        let spec = ladder_at(6.5, 0.0);
        let rates = rates_of(&spec);
        for w in rates.windows(2) {
            assert!(
                price(&spec, w[1], 30) > price(&spec, w[0], 30),
                "{} should price above {}",
                w[1],
                w[0]
            );
        }
    }

    #[test]
    fn curve_is_concave_in_rate() {
        // Per-step price improvement shrinks as rate climbs above par and
        // per-step cost grows as rate drops below par: second differences
        // are never positive.
        let spec = ladder_at(6.5, 0.0);
        let rates = rates_of(&spec);
        for w in rates.windows(3) {
            let d1 = price(&spec, w[1], 30) - price(&spec, w[0], 30);
            let d2 = price(&spec, w[2], 30) - price(&spec, w[1], 30);
            assert!(
                d2 <= d1 + 1e-9,
                "curve convex between {} and {}: {d1} then {d2}",
                w[0],
                w[2]
            );
        }
    }

    #[test]
    fn price_cap_binds_at_extreme_rebate() {
        let config = CurveConfig {
            rebate_steps: vec![2.0],
            ..CurveConfig::default()
        };
        let spec = generate_ladder(6.5, 0.0, &config).unwrap();
        assert_eq!(price(&spec, 8.0, 15), 103.5);
    }

    #[test]
    fn lock_term_spreads_apply_off_baseline() {
        let spec = ladder_at(6.5, 0.0);
        let p30 = price(&spec, 6.5, 30);
        assert!((price(&spec, 6.5, 15) - (p30 + 0.125)).abs() < 1e-9);
        assert!((price(&spec, 6.5, 45) - (p30 - 0.125)).abs() < 1e-9);
        assert!((price(&spec, 6.5, 60) - (p30 - 0.25)).abs() < 1e-9);
    }

    #[test]
    fn margin_shifts_every_cell_uniformly() {
        let bare = ladder_at(6.5, 0.0);
        let margined = ladder_at(6.5, 1.0);
        for (key, v) in bare["prices"].as_object().unwrap() {
            let with_margin = margined["prices"][key].as_f64().unwrap();
            assert!(
                (v.as_f64().unwrap() - with_margin - 1.0).abs() < 1e-9,
                "cell {key} margin mismatch"
            );
        }
    }

    #[test]
    fn off_grid_par_interpolates_fractional_steps() {
        // Par 6.56 sits 0.06 above the 6.5 grid rate, so 6.5 prices 0.48
        // of a step into the first buydown band (0.48 * 0.40 pts cost).
        let spec = ladder_at(6.56, 0.0);
        let rates = rates_of(&spec);
        assert!(
            rates.contains(&6.5),
            "absolute eighths grid regardless of par"
        );
        let at_6_5 = price(&spec, 6.5, 30);
        assert!((at_6_5 - (100.0 - 0.48 * 0.40)).abs() < 0.001);
    }

    #[test]
    fn generated_spec_passes_rate_sheet_validation() {
        let spec = ladder_at(6.5, 1.0);
        let parsed = RateSheetSpec::parse(&spec).expect("ladder is a valid spec");
        assert_eq!(parsed.rates.len(), 25);
        assert_eq!(parsed.grid().len(), 100);
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        assert!(generate_ladder(0.0, 0.0, &CurveConfig::default()).is_err());
        assert!(generate_ladder(f64::NAN, 0.0, &CurveConfig::default()).is_err());
        assert!(generate_ladder(6.5, f64::INFINITY, &CurveConfig::default()).is_err());
        let bad = CurveConfig {
            step: 0.0,
            ..CurveConfig::default()
        };
        assert!(generate_ladder(6.5, 0.0, &bad).is_err());
    }
}
