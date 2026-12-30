//! What a transmitter sends out, and what is left of it at a distance. All of it
//! is for one antenna in free space, far enough from it.

use std::f64::consts::{PI, TAU};

/// Metres per second.
const LIGHT: f64 = 299_792_458.0;

/// The impedance of free space over 4π, in ohms.
const FREE_SPACE: f64 = 30.0;

/// The power that an antenna without a preferred direction would need to be as
/// strong as this one is in its best direction (EIRP), in dBm.
pub fn radiated_dbm(power_dbm: f64, gain_dbi: f64, loss_db: f64) -> f64 {
    power_dbm + gain_dbi - loss_db
}

pub fn watts(dbm: f64) -> f64 {
    10_f64.powf((dbm - 30.0) / 10.0)
}

/// Closer than this, in metres, energy goes back and forth between the antenna
/// and its field, and nothing here is right. For a large antenna it is farther.
pub fn near_field_ends(hertz: f64) -> f64 {
    LIGHT / hertz / TAU
}

/// How strong a wave is, in one of the two ways that limits are written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Strength {
    /// In W/m².
    PowerDensity(f64),
    /// In V/m, root mean square.
    ElectricField(f64),
}

impl Strength {
    /// The distance in metres from which on the wave is weaker than this.
    pub fn reached_at(self, radiated_dbm: f64) -> f64 {
        let watts = watts(radiated_dbm);
        match self {
            Self::PowerDensity(own) => (watts / (4.0 * PI * own)).sqrt(),
            Self::ElectricField(own) => (FREE_SPACE * watts).sqrt() / own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(value: f64, wanted: f64) -> bool {
        (value / wanted - 1.0).abs() < 1e-3
    }

    #[test]
    fn a_better_antenna_radiates_more_and_a_longer_cable_less() {
        assert_eq!(radiated_dbm(17.0, 2.0, 1.0), 18.0);
        assert_eq!(radiated_dbm(17.0, 5.0, 1.0), 21.0);
        assert!(close(watts(20.0), 0.1) && close(watts(30.0), 1.0));
    }

    #[test]
    fn four_times_the_power_reaches_twice_as_far() {
        let limit = Strength::PowerDensity(10.0);
        // 100 mW over the 0.01 m² of a ball of 28 mm.
        assert!(close(limit.reached_at(20.0), 0.02821));
        let four_times = 20.0 + 10.0 * 4_f64.log10();
        assert!(close(limit.reached_at(four_times), 2.0 * 0.02821));
    }

    /// 61.4 V/m and 10 W/m² are the same wave.
    #[test]
    fn a_field_and_a_power_density_that_belong_together_are_reached_at_one_distance() {
        let field = Strength::ElectricField((10.0 * 4.0 * PI * FREE_SPACE).sqrt());
        let density = Strength::PowerDensity(10.0);
        assert!(close(field.reached_at(18.0), density.reached_at(18.0)));
    }

    #[test]
    fn the_near_field_is_larger_at_a_lower_frequency() {
        assert!(close(near_field_ends(2.4e9), 0.01988));
        assert!(close(near_field_ends(868e6), 0.05497));
    }
}
