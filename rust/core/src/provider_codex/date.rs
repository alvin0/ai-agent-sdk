//! Read canonical UTC last-refresh timestamps from either SDK.
fn digits(value: &str, width: usize) -> Option<u32> {
    if value.len() != width || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn year_start(year: u32) -> i64 {
    let n = i64::from(year) - 1;
    365 * n + n / 4 - n / 100 + n / 400
}

fn day_number(date: &str) -> Option<i64> {
    let [year, month, day]: [&str; 3] = date.split('-').collect::<Vec<_>>().try_into().ok()?;
    let year = digits(year, 4)?;
    let month = digits(month, 2)?.checked_sub(1)?;
    let day = digits(day, 2)?.checked_sub(1)?;
    let february = year_start(year + 1) - year_start(year) - 337;
    let lengths = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (previous, current) = lengths.split_at_checked(usize::try_from(month).ok()?)?;
    if i64::from(day) >= *current.first()? {
        return None;
    }
    Some(year_start(year) - year_start(1970) + previous.iter().sum::<i64>() + i64::from(day))
}

pub(super) fn utc_ms(value: &str) -> Option<f64> {
    let (date, time) = value.strip_suffix('Z')?.split_once('T')?;
    let day = day_number(date)?;
    let (time, millis) = time.split_once('.').unwrap_or((time, "000"));
    let [hour, minute, second]: [&str; 3] = time.split(':').collect::<Vec<_>>().try_into().ok()?;
    let hour = digits(hour, 2)?;
    let minute = digits(minute, 2)?;
    let second = digits(second, 2)?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let seconds = hour * 3600 + minute * 60 + second;
    let days = f64::from(i32::try_from(day).ok()?);
    Some(days * 86_400_000.0 + f64::from(seconds * 1000 + digits(millis, 3)?))
}
