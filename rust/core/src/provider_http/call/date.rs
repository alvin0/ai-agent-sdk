//! Host-independent Retry-After timestamps. Unzoned HTTP dates denote UTC.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Convert IMF-fixdate, legacy HTTP dates, numeric offsets and ISO timestamps to Unix milliseconds.
pub fn http_date_ms(value: &str) -> Option<i64> {
    if value.as_bytes().get(4) == Some(&b'-') {
        return iso(value);
    }
    let fields: Vec<_> = value.split_ascii_whitespace().collect();
    let (days, clock, zone) = match fields.as_slice() {
        [weekday, day, month, year, clock, zone] => {
            let days = epoch_days(decimal(year, 4)?, month, day_of_month(day)?)?;
            let weekdays = ["Thu,", "Fri,", "Sat,", "Sun,", "Mon,", "Tue,", "Wed,"];
            let index = usize::try_from(days.rem_euclid(7)).ok()?;
            if weekdays.get(index) != Some(weekday) {
                return None;
            }
            (days, clock, *zone)
        }
        [weekday, date, clock, zone] if weekday.ends_with(',') => {
            let [day, month, year] = parts(date, '-')?;
            let year = decimal(year, 2)?;
            let year = if year < 50 { 2000 + year } else { 1900 + year };
            (epoch_days(year, month, decimal(day, 2)?)?, clock, *zone)
        }
        [weekday, month, day, clock, year] if weekday.len() == 3 => {
            (epoch_days(decimal(year, 4)?, month, day_of_month(day)?)?, clock, "GMT")
        }
        _ => return None,
    };
    timestamp(days, clock, zone)
}

fn parts<const N: usize>(input: &str, separator: char) -> Option<[&str; N]> {
    input.split(separator).collect::<Vec<_>>().try_into().ok()
}

fn day_of_month(day: &str) -> Option<i64> {
    decimal(day, 2).or_else(|| decimal(day, 1))
}

fn iso(input: &str) -> Option<i64> {
    let (date, time) = input.split_once(['T', 't', ' ']).unwrap_or((input, "00:00:00Z"));
    let [year, month, day] = parts(date, '-')?;
    let month = usize::try_from(decimal(month, 2)?).ok()?.checked_sub(1)?;
    let days = epoch_days(decimal(year, 4)?, MONTHS.get(month)?, decimal(day, 2)?)?;
    let cut = time.find(['+', '-', 'Z', 'z']).unwrap_or(time.len());
    timestamp(days, time.get(..cut)?, time.get(cut..)?)
}

fn timestamp(days: i64, clock: &str, zone: &str) -> Option<i64> {
    let (clock, ms) = match clock.split_once('.') {
        Some((clock, fraction)) => (clock, fraction_ms(fraction)?),
        None => (clock, 0),
    };
    let (hour, rest) = clock.split_once(':')?;
    let (minute, second) = rest.split_once(':').unwrap_or((rest, "00"));
    let minutes = minutes(hour, minute)? - offset(zone)?;
    let seconds = decimal(second, 2)?;
    if seconds >= 60 {
        return None;
    }
    Some(((days * 1440 + minutes) * 60 + seconds) * 1000 + ms)
}

fn fraction_ms(value: &str) -> Option<i64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut digits = value.bytes().chain(std::iter::repeat(b'0'));
    Some(
        digits
            .by_ref()
            .take(3)
            .fold(0, |sum, digit| 10 * sum + i64::from(digit - b'0')),
    )
}

fn minutes(hour: &str, minute: &str) -> Option<i64> {
    let hour = decimal(hour, 2)?;
    let minute = decimal(minute, 2)?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn offset(zone: &str) -> Option<i64> {
    let sign = match zone {
        "Z" | "z" | "" | "GMT" | "UTC" => return Some(0),
        _ if zone.starts_with('+') => 1,
        _ if zone.starts_with('-') => -1,
        _ => return None,
    };
    let rest = zone.get(3..)?;
    Some(sign * minutes(zone.get(1..3)?, rest.strip_prefix(':').unwrap_or(rest))?)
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
    let february = start(year + 1) - start(year) - 337;
    let lengths = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut days = start(year) - start(1970);
    for (name, length) in MONTHS.into_iter().zip(lengths) {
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
