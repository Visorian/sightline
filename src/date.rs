//! UTC calendar dates for review deadlines and time-limited exceptions.
use anyhow::{Result, ensure};
use std::time::UNIX_EPOCH;

fn leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn months(year: u64) -> [u64; 12] {
    [
        31,
        28 + u64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ]
}

/// Validated dates compare lexicographically.
pub fn validate(value: &str) -> Result<()> {
    let valid = value.len() == 10
        && value.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    ensure!(valid, "expected YYYY-MM-DD, got {value:?}");
    let year = value[..4].parse()?;
    let month: usize = value[5..7].parse()?;
    let day = value[8..].parse()?;
    ensure!(
        year > 0 && (1..=12).contains(&month) && (1..=months(year)[month - 1]).contains(&day),
        "invalid calendar date {value:?}"
    );
    Ok(())
}

pub fn today() -> String {
    from_days(UNIX_EPOCH.elapsed().expect("clock before 1970").as_secs() / 86_400)
}

fn from_days(mut days: u64) -> String {
    let mut year = 1970;
    loop {
        let length = 365 + u64::from(leap(year));
        if days < length {
            break;
        }
        year += 1;
        days -= length;
    }
    let mut month = 1;
    for length in months(year) {
        if days < length {
            break;
        }
        month += 1;
        days -= length;
    }
    format!("{year:04}-{month:02}-{:02}", days + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_dates_handle_century_boundaries() {
        assert_eq!(from_days(0), "1970-01-01");
        assert_eq!(from_days(11016), "2000-02-29");
        assert_eq!(from_days(47541), "2100-03-01");
        validate("2000-02-29").unwrap();
        for bad in [
            "2100-02-29",
            "2024-04-31",
            "2024-00-01",
            "2024-2-29",
            "0000-01-01",
            "2024-01-00",
        ] {
            assert!(validate(bad).is_err());
        }
    }
}
