//! Retry-After dates in HTTP's fixed IMF-fixdate format.

/// Convert a valid IMF-fixdate to Unix milliseconds without using a local time zone.
pub fn http_date_ms(value: &str) -> Option<i64> {
    if value.len() != 29 {
        return None;
    }
    let parts: [&str; 6] = value.split(' ').collect::<Vec<_>>().try_into().ok()?;
    let [weekday, day, month, year, time, "GMT"] = parts else {
        return None;
    };
    let [hour, minute, second]: [&str; 3] = time.split(':').collect::<Vec<_>>().try_into().ok()?;
    let days = epoch_days(decimal(year, 4)?, month, decimal(day, 2)?)?;
    let weekdays = ["Thu,", "Fri,", "Sat,", "Sun,", "Mon,", "Tue,", "Wed,"];
    let index = usize::try_from(days.rem_euclid(7)).ok()?;
    if weekdays.get(index).copied() != Some(weekday) {
        return None;
    }
    let hour = decimal(hour, 2)?;
    let minute = decimal(minute, 2)?;
    let second = decimal(second, 2)?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000)
}

fn decimal(value: &str, width: usize) -> Option<i64> {
    if value.len() != width || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn start(year: i64) -> i64 {
    let years = year - 1;
    365 * years + years / 4 - years / 100 + years / 400
}

fn epoch_days(year: i64, month: &str, day: i64) -> Option<i64> {
    if year < 1 || day < 1 {
        return None;
    }
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let february = start(year + 1) - start(year) - 337;
    let lengths = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut days = start(year) - start(1970);
    for (name, length) in months.into_iter().zip(lengths) {
        if name == month {
            return (day <= length).then_some(days + day - 1);
        }
        days += length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::http_date_ms;

    #[test]
    fn parses_utc_dates_and_rejects_bad_fields() {
        assert_eq!(http_date_ms("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784_111_777_000));
        assert_eq!(http_date_ms("Tue, 29 Feb 2000 00:00:00 GMT"), Some(951_782_400_000));
        for invalid in ["Mon, 29 Feb 2100 00:00:00 GMT", "Thu, 01 Jan 1970 24:00:00 GMT", "bad"] {
            assert_eq!(http_date_ms(invalid), None);
        }
    }
}
