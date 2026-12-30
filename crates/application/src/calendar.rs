//! Moments as people and programs read them, in universal time.

use std::time::{SystemTime, UNIX_EPOCH};

/// `2026-12-29`.
pub fn day(time: SystemTime) -> String {
    let days = seconds(time) / 86_400;
    // Years begin in March here, so that the odd day comes last. An era has 400
    // years, and the first one began before 1970.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (year, month) = match month {
        0..=9 => (year, month + 3),
        _ => (year + 1, month - 9),
    };
    format!("{:04}-{month:02}-{date:02}", era * 400 + year)
}

/// `2026-12-29T17:52:06Z`, as RFC 3339 has it.
pub fn moment(time: SystemTime) -> String {
    let own = seconds(time) % 86_400;
    let (hours, minutes, seconds) = (own / 3600, own / 60 % 60, own % 60);
    format!("{}T{hours:02}:{minutes:02}:{seconds:02}Z", day(time))
}

fn seconds(time: SystemTime) -> u64 {
    let since = time.duration_since(UNIX_EPOCH);
    since.map_or(0, |own| own.as_secs())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn days_are_those_of_the_calendar() {
        let at = |days: u64| day(UNIX_EPOCH + Duration::from_secs(days * 86_400 + 5));
        assert_eq!(at(0), "1970-01-01");
        assert_eq!(at(11_016), "2000-02-29");
        assert_eq!(at(11_017), "2000-03-01");
        assert_eq!(at(20_819), "2027-01-01");
    }

    #[test]
    fn a_moment_has_its_time_of_the_day() {
        let at = UNIX_EPOCH + Duration::from_secs(20_819 * 86_400 - 1);
        assert_eq!(moment(at), "2026-12-31T23:59:59Z");
    }
}
