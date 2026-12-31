//! What a transmitter sends out, and what is left of it at a distance. All of it
//! is for one antenna in free space, far enough from it.

use std::f64::consts::PI;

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

/// What several outputs of the same power have more together than one alone, in dB.
pub fn chains_db(chains: u32) -> f64 {
    10.0 * f64::from(chains).log10()
}

/// Closer than this, in metres, energy goes back and forth between a small antenna
/// and its field, and the field can be more than twice as strong as calculated
/// here. OET Bulletin 65 of the FCC puts the border at half a wavelength. For a
/// large antenna it is farther.
pub fn near_field_ends(hertz: f64) -> f64 {
    LIGHT / hertz / 2.0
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

    /// How much of this limit a transmitter takes at a distance in metres, as a
    /// share of the power: half of a field is a quarter. So the shares of what
    /// sends at the same time add up (1999/519/EC, annex IV).
    pub fn share_at(self, radiated_dbm: f64, metres: f64) -> f64 {
        (self.reached_at(radiated_dbm) / metres).powi(2)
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
    fn two_chains_send_twice_the_power_of_one() {
        assert_eq!(chains_db(1), 0.0);
        assert!(close(watts(17.0 + chains_db(2)), 2.0 * watts(17.0)));
        assert!(close(chains_db(4), 6.0206));
    }

    #[test]
    fn a_share_counts_power_in_both_ways_to_write_a_limit() {
        // 100 mW are 0.199 W/m² and 8.66 V/m at 20 cm.
        let density = Strength::PowerDensity(10.0).share_at(20.0, 0.2);
        assert!(close(density, 0.01989));
        let field = Strength::ElectricField(2.0 * 8.6603).share_at(20.0, 0.2);
        assert!(close(field, 0.25));
    }

    #[test]
    fn the_near_field_is_larger_at_a_lower_frequency() {
        assert!(close(near_field_ends(2.4e9), 0.06246));
        assert!(close(near_field_ends(868e6), 0.17269));
    }

    /// The fields of a very short antenna are known exactly. Its gain is 1.5.
    #[test]
    fn a_small_antenna_is_stronger_than_calculated_only_in_the_near_field() {
        // The electric field beside that of the wave alone, in the direction in
        // which it is highest.
        let ratio = |metres: f64| {
            let x = 2.0 * PI * metres * 2.4e9 / LIGHT;
            let across = ((1.0 - 1.0 / (x * x)).powi(2) + 1.0 / (x * x)).sqrt();
            let along = 2.0 / x * (1.0 + 1.0 / (x * x)).sqrt();
            across.max(along)
        };
        let border = near_field_ends(2.4e9);
        assert!(ratio(border) <= 1.0 && ratio(2.0 * border) <= 1.0);
        assert!(ratio(0.02) > 2.0);
    }
}
