//! 两次 WinRT 识别使用同一坐标系。英文只替换有空间对应关系的词，不猜补字符。
use crate::RawLine;

#[derive(Clone, Debug)]
pub(crate) struct Word {
    pub text: String,
    pub left: f32,
    pub right: f32,
    pub height: f32,
}

pub(crate) struct Row {
    pub line: RawLine,
    pub words: Vec<Word>,
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

fn structured(s: &str) -> bool {
    let core = s.trim_matches(|c: char| ",;()[]".contains(c));
    let date = core.len() == 10
        && core.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    if date {
        return true;
    }
    core.parse::<std::net::Ipv4Addr>().is_ok()
        || core.parse::<std::net::SocketAddrV4>().is_ok()
        || core.starts_with("https://")
        || core.starts_with("http://")
        || (core.contains('@') && core.contains('.'))
        || core.contains(":\\")
        || (core.contains('.')
            && core.matches('.').count() <= 2
            && core
                .trim_start_matches(['v', 'V'])
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
}

fn join(words: &[Word]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            let prev = &words[i - 1];
            let h = prev.height.max(w.height).max(1.0);
            let gap = w.left - prev.right;
            let tight = gap < 0.16 * h;
            let dot = |s: &str| matches!(s, "." | "．" | "·" | "。");
            let separator = dot(&w.text) || dot(&prev.text);
            let glue = separator && gap < h * 0.36
                || tight
                    && prev.text.is_ascii()
                    && w.text.is_ascii()
                    && (prev.text.ends_with([':', '/', '\\', '@', '_', '-'])
                        || w.text.starts_with([',', ':', '/', '\\', '@', '_', '-']));
            if !glue {
                out.push(' ');
            }
        }
        let between_digits = i > 0
            && i + 1 < words.len()
            && words[i - 1].text.ends_with(|c: char| c.is_ascii_digit())
            && words[i + 1].text.starts_with(|c: char| c.is_ascii_digit())
            && w.left - words[i - 1].right < words[i - 1].height * 0.36
            && words[i + 1].left - w.right < words[i + 1].height * 0.36;
        if between_digits && matches!(w.text.as_str(), "．" | "·" | "。") {
            out.push('.');
        } else {
            out.push_str(&w.text);
        }
    }
    out
}

fn replace_span(words: &mut Vec<Word>, candidate: &Word) {
    let s = candidate.text.as_str();
    if !s.is_ascii() || !s.chars().any(|c| c.is_ascii_alphanumeric()) {
        return;
    }
    let aligned = |w: &Word| {
        let center = (w.left + w.right) * 0.5;
        candidate.left <= center && center <= candidate.right
    };
    let Some(start) = words.iter().position(aligned) else {
        return;
    };
    let end = start + words[start..].iter().take_while(|w| aligned(w)).count();
    let span = &words[start..end];
    let tolerance = candidate.height.max(1.) * 0.42;
    if (span[0].left - candidate.left).abs() > tolerance
        || (span[span.len() - 1].right - candidate.right).abs() > tolerance
    {
        return;
    }
    let old = span.iter().map(|w| w.text.as_str()).collect::<String>();
    let old_digits = old.bytes().filter(u8::is_ascii_digit).count();
    let digits = s.bytes().filter(u8::is_ascii_digit).count();
    if old_digits > digits || (old != s && structured(&old)) || old.chars().all(han) {
        return;
    }
    if span.windows(2).any(|pair| {
        pair[0].text.ends_with(|c: char| c.is_ascii_digit())
            && pair[1].text.starts_with(|c: char| c.is_ascii_digit())
            && pair[1].left - pair[0].right > candidate.height * 0.42
    }) {
        return;
    }
    if old == s && (span.len() == 1 || !structured(s)) {
        return;
    }
    if !structured(s) {
        if old.chars().any(han)
            && (old.chars().filter(|c| c.is_ascii_alphanumeric()).count() < 2
                || old.chars().filter(|c| han(*c)).count() > 1)
        {
            return;
        }
        if s.len() < old.chars().count()
            || (old.is_ascii() && digits == old_digits && span.len() == 1)
        {
            return;
        }
        if old.contains('.') && !s.contains('.') {
            return;
        }
    }
    words.splice(start..end, [candidate.clone()]);
}

pub(crate) fn combine(mut primary: Vec<Row>, english: &[Row]) -> Vec<RawLine> {
    if primary.is_empty() {
        return english.iter().map(|r| r.line.clone()).collect();
    }
    for row in &mut primary {
        if row.words.is_empty() || row.words.windows(2).any(|w| w[1].left < w[0].left) {
            continue;
        }
        let Some(bounds) = &row.line.bounding_box else {
            continue;
        };
        for other in english {
            let Some(rect) = &other.line.bounding_box else {
                continue;
            };
            let overlap =
                (bounds.y + bounds.height).min(rect.y + rect.height) - bounds.y.max(rect.y);
            if overlap < bounds.height.max(rect.height) * 0.45
                || bounds.x + bounds.width <= rect.x
                || rect.x + rect.width <= bounds.x
            {
                continue;
            }
            for w in &other.words {
                replace_span(&mut row.words, w);
            }
        }
        row.line.text = join(&row.words);
    }
    primary.into_iter().map(|r| r.line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn word(text: &str, x: f32, end: f32) -> Word {
        Word {
            text: text.into(),
            left: x,
            right: end,
            height: 20.,
        }
    }
    #[test]
    fn english_address_keeps_surrounding_chinese_and_port() {
        let mut words = vec![
            word("地址", 0., 32.),
            word("19", 40., 62.),
            word("．", 65., 68.),
            word("25", 70., 92.),
            word("．", 93., 95.),
            word("40", 97., 117.),
            word("．", 119., 121.),
            word("12", 123., 144.),
            word("霉", 145., 156.),
            word("端口", 163., 200.),
            word("8080", 209., 249.),
        ];
        replace_span(&mut words, &word("19.25.40.125", 40., 156.));
        assert_eq!(join(&words), "地址 19.25.40.125 端口 8080");
    }
    #[test]
    fn do_not_borrow_numbers_from_a_different_row() {
        let row = |text: &str, y| Row {
            line: RawLine::new(
                text,
                None,
                Some(crate::BoundingBox {
                    x: 0.0,
                    y,
                    width: 1.0,
                    height: 0.1,
                }),
            ),
            words: vec![word(text, 0., 100.)],
        };
        let result = combine(vec![row("IP地址", 0.1)], &[row("192.168.0.1", 0.4)]);
        assert_eq!(result[0].text, "IP地址");
    }

    #[test]
    fn separate_numbers_are_not_merged_by_secondary_engine() {
        let mut words = vec![word("123", 0., 30.), word("456", 46., 76.)];
        replace_span(&mut words, &word("123456", 0., 76.));
        assert_eq!(join(&words), "123 456");
    }
    #[test]
    fn dates_and_separate_numbers() {
        let mut words = vec![
            word("2026", 0., 40.),
            word("一", 41., 48.),
            word("12", 50., 69.),
            word("一", 70., 77.),
            word("30", 78., 98.),
            word("8080", 113., 150.),
        ];
        replace_span(&mut words, &word("2026-12-30", 0., 98.));
        assert_eq!(join(&words), "2026-12-30 8080");
    }
    #[test]
    fn spaces_and_missing_digits_are_not_guessed() {
        assert_eq!(
            join(&[word("123", 0., 32.), word("456", 39., 70.)]),
            "123 456"
        );
        assert_eq!(
            join(&[
                word("192", 0., 33.),
                word("．", 34., 36.),
                word("168", 39., 71.)
            ]),
            "192.168"
        );
        assert_eq!(join(&[word("1921681100", 0., 100.)]), "1921681100");
        let mut words = vec![word("测试", 0., 45.)];
        replace_span(&mut words, &word("abcd", 0., 45.));
        assert_eq!(join(&words), "测试");
    }
}
