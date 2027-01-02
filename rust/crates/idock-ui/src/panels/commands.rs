use super::BarPage;
use crate::runtime::preferences;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchAction {
    Preferences(Option<usize>),
    Answer,
    Volume(u8),
    Timer(u32),
    Open(BarPage),
    Desktop,
    Unavailable,
}

pub(super) struct Candidate {
    pub action: SearchAction,
    pub label: String,
    pub kind: &'static str,
}

fn clean(query: &str) -> String {
    query
        .trim()
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            '×' => '*',
            '÷' => '/',
            '−' => '-',
            _ => c,
        })
        .collect()
}

struct Expression<'a> {
    rest: &'a str,
    operations: usize,
}
impl Expression<'_> {
    fn token(&mut self, c: char) -> bool {
        if let Some(rest) = self.rest.trim_start().strip_prefix(c) {
            self.rest = rest;
            true
        } else {
            false
        }
    }
    fn atom(&mut self, depth: u8) -> Option<f64> {
        if depth >= 24 {
            return None;
        }
        let sign = if self.token('-') { -1. } else { 1. };
        if self.token('(') {
            let n = self.sum(depth + 1)?;
            return self.token(')').then_some(sign * n);
        }
        let s = self.rest.trim_start();
        let end = s
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(s.len());
        self.rest = &s[end..];
        Some(sign * s[..end].parse::<f64>().ok()?)
    }
    fn product(&mut self, depth: u8) -> Option<f64> {
        let mut n = self.atom(depth)?;
        loop {
            if self.token('*') {
                n *= self.atom(depth)?;
            } else if self.token('/') {
                n /= self.atom(depth)?;
            } else {
                break;
            }
            self.operations += 1;
        }
        n.is_finite().then_some(n)
    }
    fn sum(&mut self, depth: u8) -> Option<f64> {
        let mut n = self.product(depth)?;
        loop {
            if self.token('+') {
                n += self.product(depth)?;
            } else if self.token('-') {
                n -= self.product(depth)?;
            } else {
                break;
            }
            self.operations += 1;
        }
        n.is_finite().then_some(n)
    }
}

fn number(n: f64) -> Option<String> {
    if !n.is_finite() {
        return None;
    }
    if n == 0. {
        return Some("0".into());
    }
    if n.abs() < 1e-8 || n.abs() >= 1e15 {
        return Some(format!("{n:.9e}"));
    }
    Some(
        format!("{n:.10}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into(),
    )
}

fn unit(s: &str) -> Option<(u8, f64, f64)> {
    Some(match s.trim().to_ascii_lowercase().as_str() {
        "米" | "m" => (0, 1., 0.),
        "厘米" | "cm" => (0, 0.01, 0.),
        "毫米" | "mm" => (0, 0.001, 0.),
        "公里" | "千米" | "km" => (0, 1000., 0.),
        "英里" | "mi" => (0, 1609.344, 0.),
        "英寸" | "in" => (0, 0.0254, 0.),
        "英尺" | "ft" => (0, 0.3048, 0.),
        "克" | "g" => (1, 1., 0.),
        "公斤" | "千克" | "kg" => (1, 1000., 0.),
        "斤" => (1, 500., 0.),
        "磅" | "lb" => (1, 453.59237, 0.),
        "秒" | "s" | "sec" => (2, 1., 0.),
        "分钟" | "分" | "min" => (2, 60., 0.),
        "小时" | "时" | "h" => (2, 3600., 0.),
        "天" | "d" => (2, 86400., 0.),
        "°c" | "℃" | "摄氏度" => (3, 1., 0.),
        "°f" | "℉" | "华氏度" => (3, 5. / 9., 32.),
        "kib" => (4, 1., 0.),
        "mib" => (4, 1024., 0.),
        "gib" => (4, 1048576., 0.),
        _ => return None,
    })
}

pub(crate) fn answer(q: &str) -> Option<String> {
    if q.len() > 256 {
        return None;
    }
    let s = clean(q);
    let s = s.trim_start_matches('=').trim();
    for delimiter in ["换算成", "转换为", "转", " to ", " TO ", "->"] {
        if let Some((from, to)) = s.split_once(delimiter) {
            let end = from.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')?;
            let n = from[..end].parse::<f64>().ok()?;
            let (a, f, o) = unit(&from[end..])?;
            let (b, g, p) = unit(to)?;
            if a != b {
                return None;
            }
            return Some(format!("{} {}", number((n - o) * f / g + p)?, to.trim()));
        }
    }
    let mut expr = Expression {
        rest: s,
        operations: 0,
    };
    let n = expr.sum(0)?;
    if expr.operations == 0 || !expr.rest.trim().is_empty() {
        return None;
    }
    number(n)
}

fn command(q: &str) -> Option<SearchAction> {
    let query = clean(q).to_ascii_lowercase();
    let q = query.trim();
    if let Some(s) = q.strip_prefix("音量").or_else(|| q.strip_prefix("volume")) {
        let s = s.trim().strip_suffix('%').unwrap_or(s.trim()).trim();
        let value = s.parse::<u8>().ok()?;
        return (value <= 100).then_some(SearchAction::Volume(value));
    }
    let s = q
        .strip_prefix("倒计时")
        .or_else(|| q.strip_prefix("计时"))
        .or_else(|| q.strip_prefix("timer"))?
        .trim();
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let factor = match s[end..].trim() {
        "分钟" | "分" | "min" | "m" => 60.,
        "秒" | "s" | "sec" => 1.,
        "小时" | "时" | "h" => 3600.,
        _ => return None,
    };
    let seconds = s[..end].parse::<f64>().ok()? * factor;
    (seconds >= 1. && seconds < 86400. && (seconds.round() - seconds).abs() < 1e-8)
        .then_some(SearchAction::Timer(seconds.round() as u32))
}

pub(super) fn candidates(q: &str, tab: usize, timer_block: Option<&'static str>) -> Vec<Candidate> {
    let mut rows = Vec::new();
    if q.trim().is_empty() || !matches!(tab, 0 | 4) {
        return rows;
    }
    if tab == 0 {
        if let Some(value) = answer(q) {
            rows.push(Candidate {
                action: SearchAction::Answer,
                label: format!("= {value}"),
                kind: "计算结果",
            });
        }
        if let Some(action) = command(q) {
            let (action, label) = match action {
                SearchAction::Volume(n) => (action, format!("将系统音量设为 {n}%")),
                SearchAction::Timer(_) if timer_block.is_some() => {
                    (SearchAction::Unavailable, timer_block.unwrap().into())
                }
                SearchAction::Timer(n) => (
                    action,
                    format!(
                        "开始倒计时  {:02}:{:02}:{:02}",
                        n / 3600,
                        n / 60 % 60,
                        n % 60
                    ),
                ),
                _ => unreachable!(),
            };
            rows.push(Candidate {
                action,
                label,
                kind: if action == SearchAction::Unavailable {
                    "不可用"
                } else {
                    "回车执行"
                },
            });
        }
    }
    let q = clean(q).to_ascii_lowercase();
    match q.as_str() {
        "idock" | "idock设置" | "idock 设置" | "偏好设置" | "preferences" => {
            rows.push(Candidate {
                action: SearchAction::Preferences(None),
                label: "打开 iDock 偏好设置".into(),
                kind: "iDock",
            })
        }
        "系统音量" | "音量" | "volume" if tab == 0 => rows.push(Candidate {
            action: SearchAction::Open(BarPage::Volume),
            label: "调整音量 · 也可输入「音量 35」".into(),
            kind: "控制中心",
        }),
        "控制中心" | "control center" if tab == 0 => rows.push(Candidate {
            action: SearchAction::Open(BarPage::Center),
            label: "打开控制中心".into(),
            kind: "快捷操作",
        }),
        "日历" | "calendar" if tab == 0 => rows.push(Candidate {
            action: SearchAction::Open(BarPage::Calendar),
            label: "打开日历".into(),
            kind: "快捷操作",
        }),
        "显示桌面" | "show desktop" if tab == 0 => rows.push(Candidate {
            action: SearchAction::Desktop,
            label: "显示桌面".into(),
            kind: "回车执行",
        }),
        _ => {}
    }
    let term = q.strip_prefix("idock ").unwrap_or(&q);
    for (i, page, name) in preferences::matching_settings(term) {
        rows.push(Candidate {
            action: SearchAction::Preferences(Some(i)),
            label: format!("{name}  ·  {page}"),
            kind: "iDock 设置",
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculation_precedence_and_bounds() {
        assert_eq!(answer("（２＋３）×４－５÷２").as_deref(), Some("17.5"));
        assert_eq!(answer("-5+2*3").as_deref(), Some("1"));
        assert_eq!(answer("0.1+0.2").as_deref(), Some("0.3"));
        for s in ["", "2026", "1/0", "1+2abc", "2**3", "(1+2", "1+", "3.2.1+1"] {
            assert_eq!(answer(s), None);
        }
        assert_eq!(
            answer(&format!("{}1+1{}", "(".repeat(70), ")".repeat(70))),
            None
        );
    }
    #[test]
    fn units_are_dimension_checked() {
        assert_eq!(answer("1 英里 转 米").as_deref(), Some("1609.344 米"));
        assert_eq!(answer("32°F to °C").as_deref(), Some("0 °C"));
        assert_eq!(answer("２小时换算成分钟").as_deref(), Some("120 分钟"));
        assert_eq!(answer("1 GiB to MiB").as_deref(), Some("1024 MiB"));
        assert_eq!(answer("1米转秒"), None);
    }
    #[test]
    fn typed_commands_do_not_accept_partial_input() {
        assert_eq!(command("音量 ３５％"), Some(SearchAction::Volume(35)));
        assert_eq!(command("timer 1.5min"), Some(SearchAction::Timer(90)));
        assert_eq!(command("倒计时 25 分钟"), Some(SearchAction::Timer(1500)));
        for s in [
            "timer 0s",
            "timer 24h",
            "volume 101",
            "音量 -1",
            "音量 23x",
            "timer 2",
            "音量",
        ] {
            assert_eq!(command(s), None);
        }
    }
}
