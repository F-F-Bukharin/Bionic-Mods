//! calc: a small expression evaluator, because language models are bad at arithmetic.
//! + - * / % ^ (right-associative), parentheses, unary minus, `50*20%` as a percentage,
//! and sqrt abs round floor ceil ln log exp sin cos tan min max pi e.
//! Whole numbers stay exact (i128) through + - * / % ^ while they fit; the rest is f64.

#[derive(Clone, Copy, Debug)]
pub struct V {
    f: f64,
    i: Option<i128>,
}

impl V {
    fn float(f: f64) -> V {
        V { f, i: (f.fract() == 0.0 && f.abs() < 9e15).then_some(f as i128) }
    }
    fn int(i: i128) -> V {
        V { f: i as f64, i: Some(i) }
    }
}

fn bin(a: V, b: V, op: u8) -> V {
    if let (Some(x), Some(y)) = (a.i, b.i) {
        let r = match op {
            b'+' => x.checked_add(y),
            b'-' => x.checked_sub(y),
            b'*' => x.checked_mul(y),
            b'/' => (y != 0 && x % y == 0).then(|| x / y),
            b'%' => (y != 0).then(|| x % y),
            b'^' => (0..=126).contains(&y).then(|| x.checked_pow(y as u32)).flatten(),
            _ => None,
        };
        if let Some(r) = r {
            return V::int(r);
        }
    }
    V::float(match op {
        b'+' => a.f + b.f,
        b'-' => a.f - b.f,
        b'*' => a.f * b.f,
        b'/' => a.f / b.f,
        b'%' => a.f % b.f,
        _ => a.f.powf(b.f),
    })
}

pub fn eval(src: &str) -> Result<V, String> {
    let s: String = src
        .chars()
        .map(|c| match c {
            '×' | '·' => '*',
            '÷' => '/',
            '−' => '-',
            c => c,
        })
        .collect::<String>()
        .replace("**", "^");
    let mut p = P { b: s.as_bytes(), i: 0, depth: 0 };
    let v = p.expr()?;
    p.ws();
    if p.i < p.b.len() {
        return Err(format!("can't read {:?} (write 2*(3+4), not 2(3+4))", &s[p.i..]));
    }
    if v.i.is_none() && !v.f.is_finite() {
        return Err("the result isn't a finite number (division by zero?)".into());
    }
    Ok(v)
}

/// Exact whole numbers as they are; others to 12 significant digits.
pub fn fmt(v: V) -> String {
    if let Some(i) = v.i {
        return i.to_string();
    }
    let (v, a) = (v.f, v.f.abs());
    if a != 0.0 && !(1e-6..1e15).contains(&a) {
        let s = format!("{v:.11e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        return format!("{m}e{e}");
    }
    let digits = (11 - a.log10().floor() as i32).clamp(0, 15) as usize;
    let s = format!("{v:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// How deep brackets, signs and powers may nest. Every recursion passes through `unary`, so it
/// counts there; deeper input would overflow the stack, which kills the whole process.
const MAX_DEPTH: usize = 200;

struct P<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.b.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<V, String> {
        let mut v = self.term()?;
        loop {
            let op = match self.peek() {
                Some(c @ (b'+' | b'-')) => c,
                _ => return Ok(v),
            };
            self.i += 1;
            v = bin(v, self.term()?, op);
        }
    }
    fn term(&mut self) -> Result<V, String> {
        let mut v = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(c @ (b'*' | b'/' | b'%')) => c,
                _ => return Ok(v),
            };
            self.i += 1;
            v = bin(v, self.unary()?, op);
        }
    }
    fn unary(&mut self) -> Result<V, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("the expression nests deeper than {MAX_DEPTH} levels"));
        }
        let r = self.unary_inner();
        self.depth -= 1;
        r
    }
    fn unary_inner(&mut self) -> Result<V, String> {
        if self.eat(b'-') {
            let v = self.unary()?;
            Ok(V { f: -v.f, i: v.i.and_then(i128::checked_neg) })
        } else if self.eat(b'+') {
            self.unary()
        } else {
            self.power()
        }
    }
    fn power(&mut self) -> Result<V, String> {
        let mut base = self.atom()?;
        // a percentage: % followed by the end, an operator or a closing bracket
        if self.peek() == Some(b'%') {
            let save = self.i;
            self.i += 1;
            match self.peek() {
                None | Some(b')' | b'+' | b'-' | b'*' | b'/' | b',' | b'^') => base = V::float(base.f / 100.0),
                _ => self.i = save,
            }
        }
        if self.eat(b'^') { Ok(bin(base, self.unary()?, b'^')) } else { Ok(base) }
    }
    fn atom(&mut self) -> Result<V, String> {
        if self.eat(b'(') {
            let v = self.expr()?;
            if !self.eat(b')') {
                return Err("a ( is missing its )".into());
            }
            return Ok(v);
        }
        let Some(c) = self.peek() else { return Err("the expression ends too early".into()) };
        let start = self.i;
        if c.is_ascii_digit() || c == b'.' {
            while self.i < self.b.len() && (self.b[self.i].is_ascii_digit() || self.b[self.i] == b'.' || self.b[self.i] == b'_') {
                self.i += 1;
            }
            // exponent: 1e6, 2.5E-3
            if self.i < self.b.len() && (self.b[self.i] | 32) == b'e' {
                let mut j = self.i + 1;
                if j < self.b.len() && (self.b[j] == b'+' || self.b[j] == b'-') {
                    j += 1;
                }
                if j < self.b.len() && self.b[j].is_ascii_digit() {
                    self.i = j;
                    while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                        self.i += 1;
                    }
                }
            }
            let t = String::from_utf8_lossy(&self.b[start..self.i]).replace('_', "");
            if let Ok(i) = t.parse::<i128>() {
                return Ok(V::int(i));
            }
            return t.parse().map(V::float).map_err(|_| format!("{t:?} isn't a number"));
        }
        if c.is_ascii_alphabetic() {
            while self.i < self.b.len() && self.b[self.i].is_ascii_alphanumeric() {
                self.i += 1;
            }
            let name = String::from_utf8_lossy(&self.b[start..self.i]).to_ascii_lowercase();
            match name.as_str() {
                "pi" => return Ok(V::float(std::f64::consts::PI)),
                "e" => return Ok(V::float(std::f64::consts::E)),
                _ => {}
            }
            if !self.eat(b'(') {
                return Err(format!("unknown name {name:?}"));
            }
            let mut args = vec![self.expr()?];
            while self.eat(b',') {
                args.push(self.expr()?);
            }
            if !self.eat(b')') {
                return Err(format!("{name}( is missing its )"));
            }
            let a = args[0];
            let one = |f: fn(f64) -> f64| if args.len() == 1 { Ok(V::float(f(a.f))) } else { Err(format!("{name} takes one number")) };
            // functions that keep an exact whole number exact
            let keep = |f: fn(f64) -> f64| if a.i.is_some() && args.len() == 1 { Ok(V { f: f(a.f), i: a.i.map(i128::abs).filter(|_| name == "abs").or(a.i) }) } else { one(f) };
            return match name.as_str() {
                "sqrt" => one(f64::sqrt),
                "abs" => keep(f64::abs),
                "floor" => keep(f64::floor),
                "ceil" => keep(f64::ceil),
                "ln" => one(f64::ln),
                "log" | "log10" => one(f64::log10),
                "exp" => one(f64::exp),
                "sin" => one(f64::sin),
                "cos" => one(f64::cos),
                "tan" => one(f64::tan),
                "round" => match args.len() {
                    1 => keep(f64::round),
                    2 => {
                        let m = 10f64.powi(args[1].f as i32);
                        Ok(V::float((a.f * m).round() / m))
                    }
                    _ => Err("round takes a number and optionally the decimals".into()),
                },
                "min" => Ok(args.iter().copied().fold(a, |x, y| if y.f < x.f { y } else { x })),
                "max" => Ok(args.iter().copied().fold(a, |x, y| if y.f > x.f { y } else { x })),
                _ => Err(format!("unknown function {name}")),
            };
        }
        Err(format!("can't read {:?}", String::from_utf8_lossy(&self.b[self.i..])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> String {
        eval(s).map(fmt).unwrap_or_else(|e| format!("ERR {e}"))
    }

    #[test]
    fn evaluates() {
        assert_eq!(c("2 + 3 * 4"), "14");
        assert_eq!(c("(2 + 3) * 4"), "20");
        assert_eq!(c("-2^2"), "-4");
        assert_eq!(c("2^3^2"), "512");
        assert_eq!(c("0.1 + 0.2"), "0.3");
        assert_eq!(c("10 / 4"), "2.5");
        assert_eq!(c("7 % 3"), "1");
        assert_eq!(c("50 * 20%"), "10");
        assert_eq!(c("sqrt(16) + max(1, 9, 3)"), "13");
        assert_eq!(c("round(pi, 4)"), "3.1416");
        assert_eq!(c("1e3 * 2"), "2000");
        assert_eq!(c("3 × 4 ÷ 2"), "6");
        assert_eq!(c("2 ** 10"), "1024");
        assert_eq!(c("1/3"), "0.333333333333");
        assert_eq!(c("abs(-5)"), "5");
        assert_eq!(c("123456789 * 987654321"), "121932631112635269");
        assert_eq!(c("2^100"), "1267650600228229401496703205376");
        assert_eq!(c("2^200"), "1.60693804426e60");
        assert!(c("1/0").starts_with("ERR"));
        assert!(c("2(3)").starts_with("ERR"));
        assert!(c("foo(1)").starts_with("ERR"));
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        // within the limit still works
        let ok = format!("{}1{}", "(".repeat(150), ")".repeat(150));
        assert_eq!(c(&ok), "1");
        assert_eq!(c(&format!("{}5", "-".repeat(150))), "5");
        // far past it: an error, where before the stack overflowed and the process died
        for s in [format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000)), format!("{}1", "-".repeat(100_000)), "2^".repeat(100_000) + "2"] {
            let r = c(&s);
            assert!(r.starts_with("ERR") && r.contains("nests deeper"), "{}", cut_str(&r));
        }
    }

    fn cut_str(s: &str) -> &str {
        &s[..s.len().min(80)]
    }
}
