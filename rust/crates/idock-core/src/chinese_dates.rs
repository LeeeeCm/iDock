/// Exact port of `ChineseDates.cs` using the 1901–2100 lunisolar table
/// verified bit-for-bit against .NET `ChineseLunisolarCalendar`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChineseDate {
    pub lunar: String,
    pub short: String,
    pub events: String,
    pub shift: &'static str,
}

impl ChineseDate {
    pub fn summary(&self) -> String {
        let shift_label = match self.shift {
            "休" => "放假",
            "班" => "调休上班",
            _ => "",
        };
        let mut parts = Vec::new();
        if !self.lunar.is_empty() {
            parts.push(self.lunar.as_str());
        }
        if !self.events.is_empty() {
            parts.push(self.events.as_str());
        }
        if !shift_label.is_empty() {
            parts.push(shift_label);
        }
        parts.join(" · ")
    }
}

const MONTHS: [&str; 12] = [
    "正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "冬月", "腊月",
];

const TERMS: [&str; 24] = [
    "小寒", "大寒", "立春", "雨水", "惊蛰", "春分", "清明", "谷雨", "立夏", "小满", "芒种", "夏至",
    "小暑", "大暑", "立秋", "处暑", "白露", "秋分", "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
];

const STEMS: [char; 10] = ['甲', '乙', '丙', '丁', '戊', '己', '庚', '辛', '壬', '癸'];
const BRANCHES: [char; 12] = ['子', '丑', '寅', '卯', '辰', '巳', '午', '未', '申', '酉', '戌', '亥'];
const ANIMALS: [char; 12] = ['鼠', '牛', '虎', '兔', '龙', '蛇', '马', '羊', '猴', '鸡', '狗', '猪'];
const DIGITS: [char; 10] = ['十', '一', '二', '三', '四', '五', '六', '七', '八', '九'];

// Hong Kong Observatory, UTC+8. Two day numbers per month, starting in January (2020..=2035).
const TERM_DAYS: [&str; 16] = [
    "062004190520041905200521062207220722082307220721", // 2020
    "052003180520042005210521072207230723082307220721",
    "052004190520052005210621072307230723082307220722",
    "052004190621052006210621072308230823082408220722",
    "062004190520041905200521062207220722082307220621",
    "052003180520042005210521072207230723082307220721",
    "052004180520052005210521072307230723082307220722",
    "052004190621052006210621072308230823082307220722",
    "062004190520041905200521062207220722082307220621",
    "052003180520042005210521072207230723082307220721",
    "052004180520052005210521072307230723082307220722",
    "052004190621052006210621072308230823082307220722",
    "062004190520041905200521062207220722082307220621",
    "052003180520042005210521072207230723082307220721",
    "052004180520052005210521072307230723082307220722",
    "052004190621052006210621072308230823082307220722",
];

// Packed 1901..=2100 lunisolar year entries matching .NET `ChineseLunisolarCalendar`:
// - bits 0..12: 30-day bitmask for raw 1-based month index `m` (bit `m-1` = 1 => 30 days, 0 => 29 days)
// - bits 13..16: `GetLeapMonth(year)` (0 if no leap month, else raw 1-based leap month 2..=13)
// - bits 17..21: Gregorian day of Chinese New Year (1..=31)
// - bit 22: Gregorian month of Chinese New Year minus 1 (0 = Jan, 1 = Feb)
const LUNAR_YEARS: [u32; 200] = [
    0x660752, 0x500EA5, 0x3AD64A, 0x60064B, 0x480A9B, 0x32B556, 0x5A056A, 0x440B59, 0x2C7752, 0x540752,
    0x3CFB25, 0x640B25, 0x4C0A4B, 0x34D4AB, 0x5C02AD, 0x46056B, 0x2E6B69, 0x560DA9, 0x431D92, 0x680E92,
    0x500D25, 0x38DA4D, 0x600A56, 0x4A02B6, 0x30B5B5, 0x5A06D4, 0x440EA9, 0x2E7E92, 0x540E92, 0x3CED26,
    0x62052B, 0x4C0A57, 0x34D2B6, 0x5C0B5A, 0x4806D4, 0x308EC9, 0x560749, 0x3F1693, 0x660A93, 0x50052B,
    0x36EA5B, 0x5E0AAD, 0x4A056A, 0x32BB55, 0x5A0BA4, 0x440B49, 0x2C7A93, 0x540A95, 0x3B152D, 0x620536,
    0x4C0AAD, 0x36D5AA, 0x5C05B2, 0x460DA5, 0x309D4A, 0x580D4A, 0x3F2A95, 0x640A97, 0x500556, 0x38EAB5,
    0x5E0AD5, 0x4A06D2, 0x32AEA5, 0x5A0EA5, 0x44064A, 0x2A8C97, 0x520A9B, 0x3D155A, 0x62056A, 0x4C0B69,
    0x36D752, 0x5E0B52, 0x460B25, 0x2EB64B, 0x560A4B, 0x3F34AB, 0x6402AD, 0x4E056D, 0x38EB69, 0x600DA9,
    0x4A0D92, 0x32BD25, 0x5A0D25, 0x457A4D, 0x680A56, 0x5202B6, 0x3AE5B5, 0x6206D5, 0x4C0EA9, 0x36DE92,
    0x5E0E92, 0x480D26, 0x2E8A56, 0x540A57, 0x3F34D6, 0x66035A, 0x4E06D5, 0x38D6C9, 0x600749, 0x4A0693,
    0x30B52B, 0x58052B, 0x420A5B, 0x2C755A, 0x52056A, 0x3B1B55, 0x640BA4, 0x4E0B49, 0x34DA93, 0x5C0A95,
    0x46052D, 0x2EAAAD, 0x540AB5, 0x3F55AA, 0x6605D2, 0x500DA5, 0x38FD4A, 0x600D4A, 0x4A0C95, 0x32B52E,
    0x580556, 0x420AB5, 0x2C75B2, 0x5406D2, 0x3AEEA5, 0x620725, 0x4C064B, 0x34CC97, 0x5A0CAB, 0x46055A,
    0x2E8AD6, 0x560B69, 0x3F9752, 0x660B52, 0x500B25, 0x38FA4B, 0x5E0A4B, 0x4804AB, 0x30C55B, 0x5805AD,
    0x420B6A, 0x2C7B52, 0x540D92, 0x3D1D25, 0x620D25, 0x4C0A55, 0x34D4AD, 0x5C04B6, 0x4405B5, 0x2E8DAA,
    0x560EC9, 0x433E92, 0x660E92, 0x500D26, 0x38EA56, 0x5E0A57, 0x4804D6, 0x30A6D5, 0x580755, 0x440749,
    0x2A8E93, 0x520693, 0x3B152B, 0x62052B, 0x4A0A5B, 0x34D55A, 0x5C056A, 0x460B65, 0x2EB74A, 0x560B4A,
    0x3F3A95, 0x660A95, 0x4E052D, 0x36EAAD, 0x5E0AB5, 0x4A05AA, 0x30ABA5, 0x580DA5, 0x440D4A, 0x2C9C95,
    0x520C96, 0x3B194E, 0x620556, 0x4C0AB5, 0x34D5B2, 0x5C06D2, 0x460EA5, 0x30AE4A, 0x54064B, 0x3D2C97,
    0x6404AB, 0x4E055B, 0x36EAD6, 0x5E0B6A, 0x4A0752, 0x32B725, 0x580B25, 0x420A8B, 0x2A749B, 0x5204AB,
];

/// Howard Hinnant's civil-from-days / days-from-civil (days since 1970-01-01).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i32 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i32 - 719_468
}

/// 0 = Sunday, 1 = Monday, ..., 6 = Saturday.
pub fn weekday_sun0(year: i32, month: u32, day: u32) -> u32 {
    (days_from_civil(year, month, day) + 4).rem_euclid(7) as u32
}

fn cny_day_number(year: i32) -> i32 {
    let entry = LUNAR_YEARS[(year - 1901) as usize];
    let cny_month = ((entry >> 22) & 1) + 1;
    let cny_day = (entry >> 17) & 0x1F;
    days_from_civil(year, cny_month, cny_day)
}

fn shift_for(year: i32, md: u32) -> &'static str {
    match (year, md) {
        (2026, 104 | 214 | 228 | 509 | 920 | 1010) | (2027, 131 | 214 | 508 | 926 | 1009) => "班",
        (2026 | 2027, 101..=103 | 501..=505 | 1001..=1007) => "休",
        (2026, 215..=223 | 404..=406 | 619..=621 | 925..=927) => "休",
        (2027, 205..=213 | 403..=405 | 609 | 915) => "休",
        _ => "",
    }
}

pub fn chinese_date_for(year: i32, month: u32, day: u32) -> ChineseDate {
    let md = month * 100 + day;
    let mut events: Vec<&'static str> = Vec::new();
    let mut lunar = String::new();
    let mut brief = String::new();

    let min_day = cny_day_number(1901); // 1901-02-19
    let max_day = days_from_civil(2101, 1, 28); // last day of lunar year 2100
    let target_day = days_from_civil(year, month, day);

    if target_day >= min_day && target_day <= max_day {
        let mut lyear = year.clamp(1901, 2100);
        if target_day < cny_day_number(lyear) {
            lyear -= 1;
        }
        let entry = LUNAR_YEARS[(lyear - 1901) as usize];
        let leap = ((entry >> 13) & 0xF) as usize;
        let months_in_year = if leap > 0 { 13 } else { 12 };
        let mut offset = target_day - cny_day_number(lyear);
        let mut raw = 1usize;
        let mut month_days = 29;
        while raw <= months_in_year {
            month_days = if ((entry >> (raw - 1)) & 1) != 0 { 30 } else { 29 };
            if offset < month_days {
                break;
            }
            offset -= month_days;
            raw += 1;
        }
        let lday = (offset + 1) as usize;
        let logical_month = if leap > 0 && raw >= leap { raw - 1 } else { raw };
        let month_name = format!(
            "{}{}",
            if raw == leap { "闰" } else { "" },
            MONTHS[logical_month - 1]
        );
        let day_name = match lday {
            10 => "初十".to_string(),
            20 => "二十".to_string(),
            30 => "三十".to_string(),
            _ => {
                let prefix = if lday < 10 {
                    '初'
                } else if lday < 20 {
                    '十'
                } else {
                    '廿'
                };
                format!("{}{}", prefix, DIGITS[lday % 10])
            }
        };
        let cycle = (lyear - 4).rem_euclid(60) as usize;
        lunar = format!(
            "农历 {}{}{}年 {}{}",
            STEMS[cycle % 10],
            BRANCHES[cycle % 12],
            ANIMALS[cycle % 12],
            month_name,
            day_name
        );
        brief = if lday == 1 { month_name } else { day_name };
        if raw == months_in_year && lday == month_days as usize {
            events.push("除夕");
        } else if raw != leap {
            if let Some(festival) = match logical_month * 100 + lday {
                101 => Some("春节"),
                115 => Some("元宵节"),
                202 => Some("龙抬头"),
                505 => Some("端午节"),
                707 => Some("七夕"),
                715 => Some("中元节"),
                815 => Some("中秋节"),
                909 => Some("重阳节"),
                1208 => Some("腊八节"),
                _ => None,
            } {
                events.push(festival);
            }
        }
    }

    if (2020..2020 + TERM_DAYS.len() as i32).contains(&year) {
        let idx = ((month - 1) * 2 + if day > 15 { 1 } else { 0 }) as usize;
        let row = TERM_DAYS[(year - 2020) as usize].as_bytes();
        let term_day = ((row[idx * 2] - b'0') * 10 + (row[idx * 2 + 1] - b'0')) as u32;
        if day == term_day {
            events.push(if idx == 6 { "清明节" } else { TERMS[idx] });
        }
    }

    if let Some(solar) = match md {
        101 => Some("元旦"),
        214 => Some("情人节"),
        308 => Some("妇女节"),
        312 => Some("植树节"),
        501 => Some("劳动节"),
        504 => Some("青年节"),
        601 => Some("儿童节"),
        701 => Some("建党节"),
        801 => Some("建军节"),
        910 => Some("教师节"),
        1001 => Some("国庆节"),
        1224 => Some("平安夜"),
        1225 => Some("圣诞节"),
        _ => None,
    } {
        events.push(solar);
    }

    if weekday_sun0(year, month, day) == 0 {
        if (508..=514).contains(&md) {
            events.push("母亲节");
        }
        if (615..=621).contains(&md) {
            events.push("父亲节");
        }
    }

    let short = events
        .first()
        .map(|s| (*s).to_string())
        .unwrap_or(brief);

    ChineseDate {
        lunar,
        short,
        events: events.join(" · "),
        shift: shift_for(year, md),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_dates_match_expected_festivals_and_shifts() {
        let spring_2026 = chinese_date_for(2026, 2, 17);
        assert_eq!(spring_2026.lunar, "农历 丙午马年 正月初一");
        assert_eq!(spring_2026.short, "春节");
        assert_eq!(spring_2026.shift, "休");

        let eve_2026 = chinese_date_for(2026, 2, 16);
        assert_eq!(eve_2026.events, "除夕");
        assert_eq!(eve_2026.shift, "休");

        let workday_2026 = chinese_date_for(2026, 2, 14);
        assert_eq!(workday_2026.events, "情人节");
        assert_eq!(workday_2026.shift, "班");

        let qingming_2026 = chinese_date_for(2026, 4, 5);
        assert_eq!(qingming_2026.short, "清明节");
        assert_eq!(qingming_2026.shift, "休");
    }
}
