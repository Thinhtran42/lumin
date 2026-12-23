use crate::models::{ItemKind, SearchItem};

pub fn try_evaluate(raw: &str) -> Option<SearchItem> {
    let q = raw.trim();
    if q.is_empty() {
        return None;
    }

    if let Some((expr, formatted, raw_copy)) = try_conversion(q) {
        return Some(SearchItem {
            id: format!("calc:{}", raw_copy),
            title: formatted.clone(),
            subtitle: format!("{} = {}", expr, formatted),
            path: raw_copy,
            kind: ItemKind::Calculator,
            extension: "calc".into(),
            score: 1_000_000,
            confirm: false,
            calc_expression: expr,
            calc_result: formatted,
        });
    }

    // Must contain at least one digit and one math operator/paren/function to avoid matching plain words
    let has_digit = q.chars().any(|c| c.is_ascii_digit());
    let has_op = q.chars().any(|c| "+-*/^%()".contains(c))
        || q.to_lowercase().starts_with("sqrt(")
        || q.to_lowercase().starts_with("sin(")
        || q.to_lowercase().starts_with("cos(");
    if !has_digit || !has_op {
        return None;
    }

    // Reject file paths like C:\Users\... or URLs
    if q.contains('\\') || q.contains("://") {
        return None;
    }

    let val = eval_math(q)?;
    if !val.is_finite() {
        return None;
    }

    let formatted = format_number(val);
    let raw_copy = format_raw_number(val);

    Some(SearchItem {
        id: format!("calc:{}", raw_copy),
        title: formatted.clone(),
        subtitle: format!("{} = {}", q, formatted),
        path: raw_copy,
        kind: ItemKind::Calculator,
        extension: "calc".into(),
        score: 1_000_000,
        confirm: false,
        calc_expression: q.to_string(),
        calc_result: formatted,
    })
}

fn try_conversion(q: &str) -> Option<(String, String, String)> {
    let lower = q.to_lowercase();
    // Patterns: "100usd to vnd", "100 usd in vnd", "50 km -> m", "30c to f"
    let (lhs, rhs) = if let Some(idx) = lower.find(" to ") {
        (&lower[..idx], &lower[idx + 4..])
    } else if let Some(idx) = lower.find(" in ") {
        (&lower[..idx], &lower[idx + 4..])
    } else if let Some(idx) = lower.find("->") {
        (&lower[..idx], &lower[idx + 2..])
    } else if let Some(idx) = lower.find(" sang ") {
        (&lower[..idx], &lower[idx + 6..])
    } else {
        return None;
    };

    let lhs = lhs.trim();
    let to_unit = rhs.trim();
    if lhs.is_empty() || to_unit.is_empty() {
        return None;
    }

    // Split numeric prefix from unit suffix on lhs
    let mut split_idx = 0;
    for (i, ch) in lhs.char_indices() {
        if ch.is_ascii_digit() || ch == '.' || ch == ',' || (i == 0 && (ch == '-' || ch == '+')) {
            split_idx = i + ch.len_utf8();
        } else {
            break;
        }
    }
    if split_idx == 0 {
        return None;
    }

    let num_str = lhs[..split_idx].replace(',', "");
    let amount: f64 = num_str.parse().ok()?;
    let from_unit = lhs[split_idx..].trim();
    if from_unit.is_empty() {
        return None;
    }

    // Currency (approximate offline reference rates relative to USD)
    if let (Some((f_rate, f_label)), Some((t_rate, t_label))) =
        (currency_rate(from_unit), currency_rate(to_unit))
    {
        let usd = amount / f_rate;
        let out = usd * t_rate;
        let formatted = format!("{} {}", format_currency(out, t_label), t_label);
        let expr = format!("{} {}", format_number(amount), f_label);
        return Some((expr, formatted, format_raw_number(out)));
    }

    // Temperature
    if let (Some(f_t), Some(t_t)) = (temp_unit(from_unit), temp_unit(to_unit)) {
        let celsius = match f_t {
            "°C" => amount,
            "°F" => (amount - 32.0) * 5.0 / 9.0,
            "K" => amount - 273.15,
            _ => return None,
        };
        let out = match t_t {
            "°C" => celsius,
            "°F" => celsius * 9.0 / 5.0 + 32.0,
            "K" => celsius + 273.15,
            _ => return None,
        };
        let formatted = format!("{} {}", format_number(out), t_t);
        let expr = format!("{} {}", format_number(amount), f_t);
        return Some((expr, formatted, format_raw_number(out)));
    }

    // Length (meters)
    if let (Some((f_m, f_l)), Some((t_m, t_l))) = (length_unit(from_unit), length_unit(to_unit)) {
        let out = amount * f_m / t_m;
        let formatted = format!("{} {}", format_number(out), t_l);
        let expr = format!("{} {}", format_number(amount), f_l);
        return Some((expr, formatted, format_raw_number(out)));
    }

    // Weight (grams)
    if let (Some((f_g, f_l)), Some((t_g, t_l))) = (weight_unit(from_unit), weight_unit(to_unit)) {
        let out = amount * f_g / t_g;
        let formatted = format!("{} {}", format_number(out), t_l);
        let expr = format!("{} {}", format_number(amount), f_l);
        return Some((expr, formatted, format_raw_number(out)));
    }

    // Data (bytes, base 1024)
    if let (Some((f_b, f_l)), Some((t_b, t_l))) = (data_unit(from_unit), data_unit(to_unit)) {
        let out = amount * f_b / t_b;
        let formatted = format!("{} {}", format_number(out), t_l);
        let expr = format!("{} {}", format_number(amount), f_l);
        return Some((expr, formatted, format_raw_number(out)));
    }

    // Time (seconds)
    if let (Some((f_s, f_l)), Some((t_s, t_l))) = (time_unit(from_unit), time_unit(to_unit)) {
        let out = amount * f_s / t_s;
        let formatted = format!("{} {}", format_number(out), t_l);
        let expr = format!("{} {}", format_number(amount), f_l);
        return Some((expr, formatted, format_raw_number(out)));
    }

    None
}

fn currency_rate(u: &str) -> Option<(f64, &'static str)> {
    match u {
        "usd" | "$" | "dollar" | "dollars" => Some((1.0, "USD")),
        "vnd" | "đ" | "d" | "dong" => Some((25_400.0, "VND")),
        "eur" | "€" | "euro" => Some((0.92, "EUR")),
        "gbp" | "£" => Some((0.79, "GBP")),
        "jpy" | "¥" | "yen" => Some((154.0, "JPY")),
        "krw" | "won" => Some((1_390.0, "KRW")),
        "cny" | "rmb" => Some((7.24, "CNY")),
        "sgd" => Some((1.34, "SGD")),
        "aud" => Some((1.53, "AUD")),
        "cad" => Some((1.39, "CAD")),
        "thb" => Some((34.5, "THB")),
        _ => None,
    }
}

fn temp_unit(u: &str) -> Option<&'static str> {
    match u {
        "c" | "°c" | "celsius" => Some("°C"),
        "f" | "°f" | "fahrenheit" => Some("°F"),
        "k" | "kelvin" => Some("K"),
        _ => None,
    }
}

fn length_unit(u: &str) -> Option<(f64, &'static str)> {
    match u {
        "mm" => Some((0.001, "mm")),
        "cm" => Some((0.01, "cm")),
        "m" | "meter" | "meters" => Some((1.0, "m")),
        "km" => Some((1000.0, "km")),
        "in" | "inch" | "inches" => Some((0.0254, "in")),
        "ft" | "foot" | "feet" => Some((0.3048, "ft")),
        "yd" => Some((0.9144, "yd")),
        "mi" | "mile" | "miles" => Some((1609.344, "mi")),
        _ => None,
    }
}

fn weight_unit(u: &str) -> Option<(f64, &'static str)> {
    match u {
        "mg" => Some((0.001, "mg")),
        "g" | "gram" | "grams" => Some((1.0, "g")),
        "kg" | "kilogram" => Some((1000.0, "kg")),
        "t" | "ton" | "tonne" => Some((1_000_000.0, "t")),
        "oz" => Some((28.349523125, "oz")),
        "lb" | "lbs" | "pound" | "pounds" => Some((453.59237, "lb")),
        _ => None,
    }
}

fn data_unit(u: &str) -> Option<(f64, &'static str)> {
    match u {
        "b" | "byte" | "bytes" => Some((1.0, "B")),
        "kb" => Some((1024.0, "KB")),
        "mb" => Some((1024.0 * 1024.0, "MB")),
        "gb" => Some((1024.0 * 1024.0 * 1024.0, "GB")),
        "tb" => Some((1024.0 * 1024.0 * 1024.0 * 1024.0, "TB")),
        _ => None,
    }
}

fn time_unit(u: &str) -> Option<(f64, &'static str)> {
    match u {
        "s" | "sec" | "secs" | "second" | "seconds" => Some((1.0, "s")),
        "m" | "min" | "mins" | "minute" | "minutes" => Some((60.0, "min")),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some((3600.0, "h")),
        "d" | "day" | "days" => Some((86400.0, "days")),
        "w" | "wk" | "week" | "weeks" => Some((604800.0, "weeks")),
        _ => None,
    }
}

fn format_currency(v: f64, label: &str) -> String {
    if matches!(label, "VND" | "JPY" | "KRW") {
        format_with_commas(v.round() as i64)
    } else {
        let rounded = (v * 100.0).round() / 100.0;
        format_number(rounded)
    }
}

fn format_raw_number(v: f64) -> String {
    let rounded = (v * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 && rounded.abs() < 1e15 {
        format!("{}", rounded.round() as i64)
    } else {
        format!("{}", rounded)
    }
}

fn format_number(v: f64) -> String {
    let rounded = (v * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 && rounded.abs() < 1e15 {
        return format_with_commas(rounded.round() as i64);
    }
    let s = format!("{:.6}", rounded);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if let Some((int_part, frac_part)) = trimmed.split_once('.') {
        if let Ok(int_val) = int_part.parse::<i64>() {
            return format!("{}.{}", format_with_commas(int_val), frac_part);
        }
    }
    trimmed.to_string()
}

fn format_with_commas(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

// --- Recursive Descent Math Evaluator ---

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            let start = i;
            let mut dot_count = 0;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                if chars[i] == '.' {
                    dot_count += 1;
                }
                i += 1;
            }
            if dot_count > 1 {
                return None;
            }
            let s: String = chars[start..i].iter().collect();
            let val: f64 = s.parse().ok()?;
            tokens.push(Token::Num(val));
            continue;
        }
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect::<String>().to_lowercase();
            tokens.push(Token::Ident(ident));
            continue;
        }
        let tok = match c {
            '+' => Token::Plus,
            '-' => Token::Minus,
            '*' | '×' => Token::Star,
            '/' | '÷' => Token::Slash,
            '%' => Token::Percent,
            '^' => Token::Caret,
            '(' => Token::LParen,
            ')' => Token::RParen,
            _ => return None,
        };
        tokens.push(tok);
        i += 1;
    }
    Some(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let t = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.next();
                    left += self.parse_term()?;
                }
                Token::Minus => {
                    self.next();
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_power()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.next();
                    left *= self.parse_power()?;
                }
                Token::Slash => {
                    self.next();
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        return None;
                    }
                    left /= right;
                }
                Token::Percent => {
                    self.next();
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        return None;
                    }
                    left %= right;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_power()?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Plus) => {
                self.next();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.next();
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.next()? {
            Token::Num(n) => Some(n),
            Token::LParen => {
                let val = self.parse_expr()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return None;
                }
                Some(val)
            }
            Token::Ident(name) => match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                "sqrt" | "sin" | "cos" | "tan" | "abs" | "ln" | "log" => {
                    if !matches!(self.next(), Some(Token::LParen)) {
                        return None;
                    }
                    let arg = self.parse_expr()?;
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return None;
                    }
                    match name.as_str() {
                        "sqrt" => Some(arg.sqrt()),
                        "sin" => Some(arg.to_radians().sin()),
                        "cos" => Some(arg.to_radians().cos()),
                        "tan" => Some(arg.to_radians().tan()),
                        "abs" => Some(arg.abs()),
                        "ln" => Some(arg.ln()),
                        "log" => Some(arg.log10()),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }
}

fn eval_math(input: &str) -> Option<f64> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return None;
    }
    let mut parser = Parser { tokens, pos: 0 };
    let val = parser.parse_expr()?;
    if parser.pos != parser.tokens.len() {
        return None;
    }
    Some(val)
}
