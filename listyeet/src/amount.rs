//! Leading amounts in todo titles ("200g Mandeln", "1,5 l Milch", "2x Brot") and merging todos that name the same thing.

use std::collections::HashMap;

use regex::Regex;

/// Amount parser for the built-in units and the configured ones, each `[singular, plural]` (plural optional).
#[derive(Clone, Debug)]
pub struct Units {
    re: Regex,
    units: Vec<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Dim {
    Count,
    Mass,
    Volume,
    /// Index of a configured unit.
    Unit(usize),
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

impl Units {
    /// `units`: validated, no spelling empty.
    pub fn new(units: &[Vec<String>]) -> Units {
        // one capture group per configured unit, after the built-in group 4
        let custom: String = units
            .iter()
            .map(|u| format!(r"|({})\.?", u.iter().map(|s| regex::escape(s)).collect::<Vec<_>>().join("|")))
            .collect();
        // `[0-9]`, not `\d`: the latter is Unicode and would break `parse::<i64>`.
        let re = Regex::new(&format!(
            r"(?i)^\s*([0-9]{{1,9}})(?:([.,])([0-9]{{1,3}}))?\s*(?:(kg|kilo|g|gramm|ml|l|liter|x|stk\.?|stück){custom})?\s+(\S.*)$"
        ))
        .expect("escaped units");
        Units { re, units: units.to_vec() }
    }

    /// Groups titles naming the same thing; the first of each group (input order) keeps the summed title.
    /// A "?" (unsure) is ignored for grouping and wins in the merged title: `3 Tomaten` + `Tomaten?` -> `4 Tomaten?`.
    pub fn merges(&self, summaries: &[&str]) -> Vec<Merge> {
        let cleaned: Vec<String> = summaries.iter().map(|s| s.replace('?', " ")).collect();
        let parsed: Vec<Amount> = cleaned.iter().map(|s| self.parse(s)).collect();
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
                let mut summary = self.format(total, first.dim, &names[g[0]], dot);
                if g.iter().any(|&i| summaries[i].contains('?')) {
                    summary.push('?');
                }
                Some(Merge { keep: g[0], absorb: g[1..].to_vec(), summary })
            })
            .collect()
    }

    /// Product name without amount, unit and "?", whitespace collapsed ("200g Mandeln?" -> "Mandeln").
    pub fn product(&self, summary: &str) -> String {
        words(self.parse(&summary.replace('?', " ")).text)
    }

    /// No amount counts as 1 piece.
    fn parse<'a>(&self, summary: &'a str) -> Amount<'a> {
        let Some(c) = self.re.captures(summary) else {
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
            _ => ((5..c.len() - 1).find(|&g| c.get(g).is_some()).map_or(Dim::Count, |g| Dim::Unit(g - 5)), 1),
        };
        Amount {
            milli: (whole * 1000 + fraction) * factor,
            dim,
            text: c.get(c.len() - 1).map_or("", |t| t.as_str()).trim(),
            dot: c.get(2).is_some_and(|s| s.as_str() == "."),
        }
    }

    /// `1,5kg Karotten`, `550g Mandeln`, `3 Milch`, `1 Glas Kirschen`, `3 Gläser Kirschen`.
    fn format(&self, milli: i64, dim: Dim, text: &str, dot: bool) -> String {
        // value in thousandths of the displayed unit
        let (value, unit) = match dim {
            Dim::Mass if milli >= 1_000_000 => (milli / 1000, "kg"),
            Dim::Mass => (milli, "g"),
            Dim::Volume if milli >= 1_000_000 => (milli / 1000, "l"),
            Dim::Volume => (milli, "ml"),
            Dim::Count => (milli, ""),
            // singular only for exactly 1
            Dim::Unit(u) => (milli, self.units[u].get(1).filter(|_| milli != 1000).unwrap_or(&self.units[u][0]).as_str()),
        };
        let space = if matches!(dim, Dim::Unit(_)) { " " } else { "" };
        let mut number = (value / 1000).to_string();
        if value % 1000 != 0 {
            number.push(if dot { '.' } else { ',' });
            number.push_str(format!("{:03}", value % 1000).trim_end_matches('0'));
        }
        format!("{number}{space}{unit} {text}")
    }
}

/// Title without "?", whitespace collapsed ("Brot? Vollkorn" -> "Brot Vollkorn").
pub fn confirmed(summary: &str) -> String {
    words(&summary.replace('?', " "))
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units() -> Units {
        Units::new(&[vec!["Glas".into(), "Gläser".into()], vec!["Pck".into()]])
    }

    #[test]
    fn merges_sum_amounts() {
        let units = units();
        let check = |titles: &[&str], want: &[(usize, &[usize], &str)]| {
            let got: Vec<_> = units.merges(titles).into_iter().map(|m| (m.keep, m.absorb, m.summary)).collect();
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
        // configured units: own kind, singular for exactly 1
        check(&["1 Glas Sauerkirschen", "2 Gläser Sauerkirschen"], &[(0, &[1], "3 Gläser Sauerkirschen")]);
        check(&["1 Pck Bourbon Vanille", "1 Pck Bourbon Vanille"], &[(0, &[1], "2 Pck Bourbon Vanille")]);
        check(&["0,5 Gläser Honig", "0,5 glas Honig"], &[(0, &[1], "1 Glas Honig")]);
        check(&["2GLÄSER Senf", "1 glas. Senf", "1 pck. Senf"], &[(0, &[1], "3 Gläser Senf")]);
        check(&["1 Glas Sauerkirschen", "Sauerkirschen", "2 Sauerkirschen", "200g Sauerkirschen"], &[(1, &[2], "3 Sauerkirschen")]);
        check(&["2 Glasnudeln", "Glasnudeln"], &[(0, &[1], "3 Glasnudeln")]);
    }

    #[test]
    fn product_strips_units() {
        let units = units();
        assert_eq!(units.product("2 Gläser Sauerkirschen?"), "Sauerkirschen");
        assert_eq!(units.product("1pck. Bourbon  Vanille"), "Bourbon Vanille");
        assert_eq!(units.product("200g Mandeln"), "Mandeln");
        assert_eq!(units.product("Glas Sauerkirschen"), "Glas Sauerkirschen");
        assert_eq!(Units::new(&[]).product("2 Gläser Sauerkirschen"), "Gläser Sauerkirschen");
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
