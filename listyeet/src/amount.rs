//! Leading amounts in todo titles ("200g Mandeln", "1,5 l Milch", "2x Brot") and merging todos that name the same thing.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

// `[0-9]`, not `\d`: the latter is Unicode and would break `parse::<i64>`.
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*([0-9]{1,9})(?:([.,])([0-9]{1,3}))?\s*(kg|kilo|g|gramm|ml|l|liter|x|stk\.?|stück)?\s+(\S.*)$")
        .expect("valid regex")
});

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Dim {
    Count,
    Mass,
    Volume,
}

struct Amount<'a> {
    /// Thousandths of the base unit: piece, g or ml.
    milli: i64,
    dim: Dim,
    /// Product text after the amount, trimmed.
    text: &'a str,
    /// Decimal separator was '.'.
    dot: bool,
}

pub struct Merge {
    pub keep: usize,
    pub absorb: Vec<usize>,
    pub summary: String,
}

/// Groups titles naming the same thing; the first of each group (input order) keeps the summed title.
/// A "?" (unsure) is ignored for grouping and wins in the merged title: `3 Tomaten` + `Tomaten?` -> `4 Tomaten?`.
pub fn merges(summaries: &[&str]) -> Vec<Merge> {
    let cleaned: Vec<String> = summaries.iter().map(|s| s.replace('?', " ")).collect();
    let parsed: Vec<Amount> = cleaned.iter().map(|s| parse(s)).collect();
    let names: Vec<String> = parsed.iter().map(|a| words(a.text)).collect();
    let mut index: HashMap<(String, Dim), usize> = HashMap::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, a) in parsed.iter().enumerate() {
        if names[i].is_empty() {
            continue;
        }
        let g = *index.entry((names[i].to_lowercase(), a.dim)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
    }
    groups
        .into_iter()
        .filter(|g| g.len() >= 2)
        .filter_map(|g| {
            let total = g.iter().try_fold(0_i64, |sum, &i| sum.checked_add(parsed[i].milli))?;
            let first = &parsed[g[0]];
            let dot = g.iter().any(|&i| parsed[i].dot);
            let mut summary = format(total, first.dim, &names[g[0]], dot);
            if g.iter().any(|&i| summaries[i].contains('?')) {
                summary.push('?');
            }
            Some(Merge { keep: g[0], absorb: g[1..].to_vec(), summary })
        })
        .collect()
}

/// Product name without amount and "?", whitespace collapsed ("200g Mandeln?" -> "Mandeln").
pub fn product(summary: &str) -> String {
    words(parse(&summary.replace('?', " ")).text)
}

/// Title without "?", whitespace collapsed ("Brot? Vollkorn" -> "Brot Vollkorn").
pub fn confirmed(summary: &str) -> String {
    words(&summary.replace('?', " "))
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// No amount counts as 1 piece.
fn parse(summary: &str) -> Amount<'_> {
    let Some(c) = AMOUNT.captures(summary) else {
        return Amount { milli: 1000, dim: Dim::Count, text: summary.trim(), dot: false };
    };
    let whole: i64 = c[1].parse().expect("1-9 ASCII digits");
    let fraction = c.get(3).map_or(0, |f| {
        f.as_str().parse::<i64>().expect("1-3 ASCII digits") * 10_i64.pow(3 - f.len() as u32)
    });
    let (dim, factor) = match c.get(4).map(|u| u.as_str().to_ascii_lowercase()).as_deref() {
        Some("kg" | "kilo") => (Dim::Mass, 1000),
        Some("g" | "gramm") => (Dim::Mass, 1),
        Some("l" | "liter") => (Dim::Volume, 1000),
        Some("ml") => (Dim::Volume, 1),
        _ => (Dim::Count, 1),
    };
    Amount {
        milli: (whole * 1000 + fraction) * factor,
        dim,
        text: c.get(5).map_or("", |t| t.as_str()).trim(),
        dot: c.get(2).is_some_and(|s| s.as_str() == "."),
    }
}

/// `1,5kg Karotten`, `550g Mandeln`, `3 Milch`.
fn format(milli: i64, dim: Dim, text: &str, dot: bool) -> String {
    // value in thousandths of the displayed unit
    let (value, unit) = match dim {
        Dim::Mass if milli >= 1_000_000 => (milli / 1000, "kg"),
        Dim::Mass => (milli, "g"),
        Dim::Volume if milli >= 1_000_000 => (milli / 1000, "l"),
        Dim::Volume => (milli, "ml"),
        Dim::Count => (milli, ""),
    };
    let mut number = (value / 1000).to_string();
    if value % 1000 != 0 {
        number.push(if dot { '.' } else { ',' });
        number.push_str(format!("{:03}", value % 1000).trim_end_matches('0'));
    }
    format!("{number}{unit} {text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_sum_amounts() {
        let check = |titles: &[&str], want: &[(usize, &[usize], &str)]| {
            let got: Vec<_> = merges(titles).into_iter().map(|m| (m.keep, m.absorb, m.summary)).collect();
            let want: Vec<_> = want.iter().map(|&(k, a, s)| (k, a.to_vec(), s.to_string())).collect();
            assert_eq!(got, want, "{titles:?}");
        };
        check(&["200g Mandeln", "350g Mandeln"], &[(0, &[1], "550g Mandeln")]);
        check(&["500g Karotten", "1kg Karotten"], &[(0, &[1], "1,5kg Karotten")]);
        check(&["5 Milch", "2 milch", "Milch"], &[(0, &[1, 2], "8 Milch")]);
        check(&["1,5 l Milch", "500ml Milch"], &[(0, &[1], "2l Milch")]);
        check(&["3 Liter Milch", "1l Milch"], &[(0, &[1], "4l Milch")]);
        check(&["1.25kg Mehl", "500g Mehl"], &[(0, &[1], "1.75kg Mehl")]);
        check(&["250 g Butter", "250g Butter"], &[(0, &[1], "500g Butter")]);
        check(&["2 Bund Petersilie", "1 Bund Petersilie"], &[(0, &[1], "3 Bund Petersilie")]);
        check(&["2x Brot", "1 Brot"], &[(0, &[1], "3 Brot")]);
        check(&["3 Tomaten", "Tomaten?"], &[(0, &[1], "4 Tomaten?")]);
        check(&["Tomaten?", "3 tomaten"], &[(0, &[1], "4 Tomaten?")]);
        check(&["2 Bio  Milch", "Bio Milch"], &[(0, &[1], "3 Bio Milch")]);
        check(&["5 Gurken", "Gurken"], &[(0, &[1], "6 Gurken")]);
        check(&["1 Lauch", "Lauch"], &[(0, &[1], "2 Lauch")]);
        check(&["350g Mandeln", "Milch", "200g mandeln"], &[(0, &[2], "550g Mandeln")]);
        check(&["500g Rispentomaten", "500g Strauchtomaten"], &[]);
        check(&["200g Mandeln", "2 Mandeln"], &[]);
        check(&["Klopapier"], &[]);
        check(&["", " "], &[]);
    }

    #[test]
    fn confirmed_removes_question_marks() {
        assert_eq!(confirmed("Hafermilch?"), "Hafermilch");
        assert_eq!(confirmed("3 Tomaten ?"), "3 Tomaten");
        assert_eq!(confirmed("Brot? Vollkorn"), "Brot Vollkorn");
        assert_eq!(confirmed("??Eier"), "Eier");
        assert_eq!(confirmed(" ? "), "");
    }
}
