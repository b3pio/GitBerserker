//! `.jsonc` theme files: JSONC parsing, base + scheme-default + theme layering, `@variable` and LESS colour
//! function evaluation, and the mapping onto GitBerserker's semantic UI tokens.
//!
//! A theme file has a `meta` block (`name`, `scheme`) and `themeValues` sections. Layering is
//! `root = base + default(scheme) + theme`, while `toolbar`/`tabsbar` (and our optional `berserker`
//! section) are `default + theme` evaluated with the resolved root in scope. `lighten`/`darken` move HSL
//! lightness by percentage points, `saturate`/`desaturate` scale saturation, `fade` sets the alpha, `mix`
//! weights its second colour and `mixLess` its first (LESS order). Anything that is not a colour (sizes, fonts,
//! `var(--x)`, `calc()`) passes through untouched.

use crate::error::{Error, Result};
use serde::Serialize;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

pub type Section = BTreeMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Dark,
    Light,
}

impl Scheme {
    pub fn parse(s: &str) -> Option<Scheme> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Scheme::Dark),
            "light" => Some(Scheme::Light),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Dark => "dark",
            Scheme::Light => "light",
        }
    }
}

// ---------------------------------------------------------------- JSONC

/// Blanks comments and trailing commas but keeps every byte offset and newline, so parse errors point at the
/// original text.
pub fn strip_jsonc(src: &str) -> String {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let b = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let (mut i, mut in_str) = (0, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if c == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
            i += 1;
        } else if c == b'"' {
            in_str = true;
            out.push(c);
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            out.extend_from_slice(b"  ");
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                i += 1;
            }
            if i < b.len() {
                out.extend_from_slice(b"  ");
                i += 2;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    let (mut i, mut in_str) = (0, false);
    while i < out.len() {
        let c = out[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b',' {
            let next = out[i + 1..].iter().find(|b| !b.is_ascii_whitespace());
            if matches!(next, Some(b'}') | Some(b']')) {
                out[i] = b' ';
            }
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

pub fn parse_jsonc(src: &str) -> Result<Value> {
    Ok(serde_json::from_str(&strip_jsonc(src))?)
}

// ---------------------------------------------------------------- colours

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Rgba {
        Rgba { r: r.clamp(0.0, 255.0), g: g.clamp(0.0, 255.0), b: b.clamp(0.0, 255.0), a: a.clamp(0.0, 1.0) }
    }

    pub fn from_u8(r: u8, g: u8, b: u8) -> Rgba {
        Rgba::new(r as f64, g as f64, b as f64, 1.0)
    }

    /// Any colour literal or colour function over literals: `#rgb[a]`, `#rrggbb[aa]`, names, `transparent`,
    /// `rgb[a]()` and `hsl[a]()`.
    pub fn parse(s: &str) -> Option<Rgba> {
        let empty = Section::new();
        match Evaluator::new(&empty).eval(s) {
            Ok(Val::Color(c)) => Some(c),
            _ => None,
        }
    }

    pub fn with_alpha(self, a: f64) -> Rgba {
        Rgba::new(self.r, self.g, self.b, a)
    }

    /// Canonical CSS: `#rrggbb` when opaque, `rgba(r,g,b,a)` otherwise.
    pub fn css(&self) -> String {
        let (r, g, b) = (self.r.round() as u8, self.g.round() as u8, self.b.round() as u8);
        if self.a >= 0.9995 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            let a = format!("{:.3}", self.a);
            let a = a.trim_end_matches('0').trim_end_matches('.');
            format!("rgba({r},{g},{b},{})", if a.is_empty() { "0" } else { a })
        }
    }

    /// Hue 0-360, saturation and lightness 0-100.
    pub fn hsl(self) -> (f64, f64, f64) {
        let (r, g, b) = (self.r / 255.0, self.g / 255.0, self.b / 255.0);
        let (min, max) = (r.min(g).min(b), r.max(g).max(b));
        let d = max - min;
        let mut h = if d == 0.0 {
            0.0
        } else if max == r {
            (g - b) / d
        } else if max == g {
            2.0 + (b - r) / d
        } else {
            4.0 + (r - g) / d
        };
        h = (h * 60.0).min(360.0);
        if h < 0.0 {
            h += 360.0;
        }
        let l = (min + max) / 2.0;
        let s = if d == 0.0 {
            0.0
        } else if l <= 0.5 {
            d / (max + min)
        } else {
            d / (2.0 - max - min)
        };
        (h, s * 100.0, l * 100.0)
    }

    pub fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> Rgba {
        let (h, s, l) = (h.rem_euclid(360.0) / 360.0, s.clamp(0.0, 100.0) / 100.0, l.clamp(0.0, 100.0) / 100.0);
        if s == 0.0 {
            return Rgba::new(l * 255.0, l * 255.0, l * 255.0, a);
        }
        let t2 = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let t1 = 2.0 * l - t2;
        let mut rgb = [0.0; 3];
        for (i, v) in rgb.iter_mut().enumerate() {
            let mut t3 = h + 1.0 / 3.0 * -(i as f64 - 1.0);
            if t3 < 0.0 {
                t3 += 1.0;
            }
            if t3 > 1.0 {
                t3 -= 1.0;
            }
            *v = 255.0
                * if 6.0 * t3 < 1.0 {
                    t1 + (t2 - t1) * 6.0 * t3
                } else if 2.0 * t3 < 1.0 {
                    t2
                } else if 3.0 * t3 < 2.0 {
                    t1 + (t2 - t1) * (2.0 / 3.0 - t3) * 6.0
                } else {
                    t1
                };
        }
        Rgba::new(rgb[0], rgb[1], rgb[2], a)
    }

    fn rounded(self) -> Rgba {
        Rgba::new(self.r.round(), self.g.round(), self.b.round(), self.a)
    }

    /// WCAG relative luminance, alpha ignored.
    pub fn luminance(self) -> f64 {
        let lin = |c: f64| {
            let c = c / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// This colour composited over `bg`.
    pub fn over(self, bg: Rgba) -> Rgba {
        let a = self.a;
        Rgba::new(self.r * a + bg.r * (1.0 - a), self.g * a + bg.g * (1.0 - a), self.b * a + bg.b * (1.0 - a), a + bg.a * (1.0 - a))
    }
}

/// WCAG contrast ratio of `fg` drawn over `bg`.
pub fn contrast(fg: Rgba, bg: Rgba) -> f64 {
    let (a, b) = (fg.over(bg).luminance(), bg.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// CSS named colours, sorted for binary search.
const NAMED: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

fn parse_hex(h: &str) -> Option<Rgba> {
    if !h.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let short = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
    let long = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    match h.len() {
        3 => Some(Rgba::from_u8(short(0)?, short(1)?, short(2)?)),
        4 => Some(Rgba::from_u8(short(0)?, short(1)?, short(2)?).with_alpha(short(3)? as f64 / 255.0)),
        6 => Some(Rgba::from_u8(long(0)?, long(2)?, long(4)?)),
        8 => Some(Rgba::from_u8(long(0)?, long(2)?, long(4)?).with_alpha(long(6)? as f64 / 255.0)),
        _ => None,
    }
}

fn parse_literal(s: &str) -> Option<Rgba> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lower = s.to_ascii_lowercase();
    if lower == "transparent" {
        return Some(Rgba::new(0.0, 0.0, 0.0, 0.0));
    }
    let i = NAMED.binary_search_by_key(&lower.as_str(), |(n, _)| n).ok()?;
    let v = NAMED[i].1;
    Some(Rgba::from_u8((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

// ---------------------------------------------------------------- values and functions

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Color(Rgba),
    /// Value, unit and the text it was written as.
    Num(f64, String, String),
    Text(String),
}

impl Val {
    pub fn css(&self) -> String {
        match self {
            Val::Color(c) => c.css(),
            Val::Num(_, _, raw) => raw.clone(),
            Val::Text(t) => t.clone(),
        }
    }
}

fn parse_number(s: &str) -> Option<(f64, &str)> {
    let t = s.trim();
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+') | Some(b'-')));
    let digits_from = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - digits_from;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let frac_from = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        digits += i - frac_from;
    }
    if digits == 0 {
        return None;
    }
    let unit = &t[i..];
    unit.bytes().all(|c| c.is_ascii_alphabetic() || c == b'%').then_some(())?;
    Some((t[..i].parse().ok()?, unit))
}

fn split_top(s: &str, sep: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut out, mut depth, mut quote, mut start) = (Vec::new(), 0i32, None::<char>, 0);
    for (i, c) in s.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && sep(c) => {
                out.push(s[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out
}

/// `name(args)` where the first `(` closes at the very end of the text.
fn split_call(e: &str) -> Option<(&str, &str)> {
    let open = e.find('(')?;
    let name = &e[..open];
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let (mut depth, mut quote) = (0i32, None::<char>);
    for (i, c) in e[open..].char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (open + i == e.len() - 1).then(|| (name, &e[open + 1..open + i]));
                }
            }
            _ => {}
        }
    }
    None
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `mix(this, other, p)` as the npm `color` library computes it: `other` carries weight `p`.
fn mix_core(this: Rgba, other: Rgba, p: f64) -> Rgba {
    let w = 2.0 * p - 1.0;
    let a = other.a - this.a;
    let w1 = ((if w * a == -1.0 { w } else { (w + a) / (1.0 + w * a) }) + 1.0) / 2.0;
    let w2 = 1.0 - w1;
    let a = other.a * p + this.a * (1.0 - p);
    let a = if a < 1.0 { (a * 255.0).round() / 255.0 } else { a };
    Rgba::new(w1 * other.r + w2 * this.r, w1 * other.g + w2 * this.g, w1 * other.b + w2 * this.b, a).rounded()
}

fn hue_shift(c: Rgba, deg: f64) -> Rgba {
    let (h, s, l) = c.hsl();
    Rgba::from_hsl(h + deg, s, l, c.a).rounded()
}

/// Theme files are untrusted input: long reference chains must fail, not exhaust the stack.
const MAX_DEPTH: usize = 200;

pub struct Evaluator<'a> {
    raw: &'a Section,
    memo: RefCell<HashMap<String, std::result::Result<Val, String>>>,
    stack: RefCell<Vec<String>>,
    depth: Cell<usize>,
}

impl<'a> Evaluator<'a> {
    pub fn new(raw: &'a Section) -> Self {
        Evaluator { raw, memo: RefCell::new(HashMap::new()), stack: RefCell::new(Vec::new()), depth: Cell::new(0) }
    }

    /// Value of variable `key`, following `@` references.
    pub fn value(&self, key: &str) -> std::result::Result<Val, String> {
        if let Some(done) = self.memo.borrow().get(key) {
            return done.clone();
        }
        if self.stack.borrow().iter().any(|k| k == key) {
            return Err(format!("circular reference at @{key}"));
        }
        let Some(src) = self.raw.get(key) else { return Err(format!("@{key} is not defined")) };
        self.stack.borrow_mut().push(key.to_string());
        let r = self.eval(src);
        self.stack.borrow_mut().pop();
        self.memo.borrow_mut().insert(key.to_string(), r.clone());
        r
    }

    pub fn eval(&self, expr: &str) -> std::result::Result<Val, String> {
        let depth = self.depth.get();
        if depth >= MAX_DEPTH {
            return Err("expression is nested too deeply".into());
        }
        self.depth.set(depth + 1);
        let r = self.eval_expr(expr);
        self.depth.set(depth);
        r
    }

    fn eval_expr(&self, expr: &str) -> std::result::Result<Val, String> {
        let e = expr.trim();
        if let Some(name) = e.strip_prefix('@') {
            let name = name.trim();
            return if is_ident(name) { self.value(name) } else { Err(format!("cannot read reference {e}")) };
        }
        if let Some((name, inner)) = split_call(e) {
            return self.call(&name.to_ascii_lowercase(), inner, e);
        }
        if let Some((v, unit)) = parse_number(e) {
            return Ok(Val::Num(v, unit.to_string(), e.to_string()));
        }
        Ok(parse_literal(e).map(Val::Color).unwrap_or_else(|| Val::Text(e.to_string())))
    }

    fn call(&self, name: &str, inner: &str, raw: &str) -> std::result::Result<Val, String> {
        let css_fn = matches!(name, "rgb" | "rgba" | "hsl" | "hsla");
        if !css_fn
            && !matches!(name, "lighten" | "darken" | "saturate" | "desaturate" | "fade" | "fadein" | "fadeout" | "spin" | "greyscale" | "grayscale" | "tint" | "shade" | "mix" | "mixless" | "contrast")
        {
            return Ok(Val::Text(raw.to_string()));
        }
        let parts: Vec<&str> = if css_fn && !inner.contains(',') { split_top(inner, |c| c.is_whitespace() || c == '/').into_iter().filter(|p| !p.is_empty()).collect() } else { split_top(inner, |c| c == ',') };
        let args = parts.iter().map(|p| self.eval(p)).collect::<std::result::Result<Vec<_>, _>>()?;
        let color = |i: usize| match args.get(i) {
            Some(Val::Color(c)) => Ok(*c),
            Some(other) => Err(format!("{name}() expects a colour but got {}", other.css())),
            None => Err(format!("{name}() is missing an argument")),
        };
        let amount = |i: usize| match args.get(i) {
            Some(Val::Num(v, u, _)) if u.is_empty() || u == "%" => Ok(*v),
            Some(other) => Err(format!("{name}() expects a percentage but got {}", other.css())),
            None => Err(format!("{name}() is missing an argument")),
        };
        let done = |c: Rgba| Ok(Val::Color(c));
        match name {
            "lighten" | "darken" => {
                let (c, p) = (color(0)?, amount(1)?);
                let (h, s, l) = c.hsl();
                done(Rgba::from_hsl(h, s, l + if name == "lighten" { p } else { -p }, c.a).rounded())
            }
            "saturate" | "desaturate" => {
                let (c, p) = (color(0)?, amount(1)? / 100.0);
                let (h, s, l) = c.hsl();
                let factor = if name == "saturate" { 1.0 + p } else { 1.0 - p };
                done(Rgba::from_hsl(h, s * factor, l, c.a).rounded())
            }
            "greyscale" | "grayscale" => {
                let c = color(0)?;
                let (h, _, l) = c.hsl();
                done(Rgba::from_hsl(h, 0.0, l, c.a).rounded())
            }
            "fade" => done(color(0)?.with_alpha(amount(1)? / 100.0)),
            "fadein" | "fadeout" => {
                let (c, p) = (color(0)?, amount(1)? / 100.0);
                done(c.with_alpha(c.a + if name == "fadein" { p } else { -p }))
            }
            "spin" => done(hue_shift(color(0)?, amount(1)?)),
            "mix" | "mixless" => {
                let (a, b) = (color(0)?, color(1)?);
                let p = if args.len() > 2 { amount(2)? / 100.0 } else { 0.5 };
                done(if name == "mix" { mix_core(a, b, p) } else { mix_core(b, a, p) })
            }
            "tint" | "shade" => {
                let (c, p) = (color(0)?, amount(1)? / 100.0);
                let base = if name == "tint" { Rgba::from_u8(255, 255, 255) } else { Rgba::from_u8(0, 0, 0) };
                done(mix_core(c, base, p))
            }
            "contrast" => {
                let c = color(0)?;
                let (mut dark, mut light) = (color(1).unwrap_or(Rgba::from_u8(0, 0, 0)), color(2).unwrap_or(Rgba::from_u8(255, 255, 255)));
                if dark.luminance() > light.luminance() {
                    std::mem::swap(&mut dark, &mut light);
                }
                let threshold = amount(3).map(|p| p / 100.0).unwrap_or(0.43);
                done(if c.luminance() < threshold { light } else { dark })
            }
            _ => {
                let channel = |v: &Val| match v {
                    Val::Num(n, u, _) if u == "%" => Some(n * 2.55),
                    Val::Num(n, u, _) if u.is_empty() => Some(*n),
                    _ => None,
                };
                let alpha = |v: &Val| match v {
                    Val::Num(n, u, _) if u == "%" => Some(n / 100.0),
                    Val::Num(n, u, _) if u.is_empty() => Some(*n),
                    _ => None,
                };
                let passthrough = || Ok(Val::Text(raw.to_string()));
                if name.starts_with("rgb") {
                    return match args.as_slice() {
                        [Val::Color(c), a] => alpha(a).map_or_else(passthrough, |a| done(c.with_alpha(a))),
                        [r, g, b] | [r, g, b, _] => match (channel(r), channel(g), channel(b), args.get(3).map(alpha)) {
                            (Some(r), Some(g), Some(b), None) => done(Rgba::new(r, g, b, 1.0)),
                            (Some(r), Some(g), Some(b), Some(Some(a))) => done(Rgba::new(r, g, b, a)),
                            _ => passthrough(),
                        },
                        _ => passthrough(),
                    };
                }
                let hue = |v: &Val| match v {
                    Val::Num(n, u, _) if u.is_empty() || u == "deg" => Some(*n),
                    Val::Num(n, u, _) if u == "turn" => Some(n * 360.0),
                    _ => None,
                };
                match args.as_slice() {
                    [h, s, l] | [h, s, l, _] => match (hue(h), channel_pct(s), channel_pct(l), args.get(3).map(alpha)) {
                        (Some(h), Some(s), Some(l), None) => done(Rgba::from_hsl(h, s, l, 1.0)),
                        (Some(h), Some(s), Some(l), Some(Some(a))) => done(Rgba::from_hsl(h, s, l, a)),
                        _ => passthrough(),
                    },
                    _ => passthrough(),
                }
            }
        }
    }
}

fn channel_pct(v: &Val) -> Option<f64> {
    match v {
        Val::Num(n, u, _) if u.is_empty() || u == "%" => Some(*n),
        _ => None,
    }
}

// ---------------------------------------------------------------- theme documents

#[derive(Debug, Clone)]
pub struct ThemeDoc {
    pub name: String,
    pub scheme: Scheme,
    pub sections: BTreeMap<String, Section>,
}

fn flat(obj: &serde_json::Map<String, Value>) -> Section {
    obj.iter()
        .filter(|(k, _)| !matches!(k.as_str(), "__proto__" | "constructor"))
        .filter_map(|(k, v)| match v {
            Value::String(s) => Some((k.clone(), s.clone())),
            Value::Number(n) => Some((k.clone(), n.to_string())),
            Value::Bool(b) => Some((k.clone(), b.to_string())),
            _ => None,
        })
        .collect()
}

pub fn parse_theme(text: &str) -> Result<ThemeDoc> {
    let v = parse_jsonc(text)?;
    let meta = v.get("meta").and_then(Value::as_object).ok_or_else(|| Error::msg("theme has no \"meta\" block"))?;
    let name = meta.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| Error::msg("theme meta needs a \"name\""))?;
    let scheme = meta.get("scheme").and_then(Value::as_str).and_then(Scheme::parse).ok_or_else(|| Error::msg("theme meta \"scheme\" must be \"light\" or \"dark\""))?;
    let values = v.get("themeValues").and_then(Value::as_object).ok_or_else(|| Error::msg("theme has no \"themeValues\" block"))?;
    let sections = values.iter().filter_map(|(sec, body)| body.as_object().map(|o| (sec.clone(), flat(o)))).collect();
    Ok(ThemeDoc { name: name.to_string(), scheme, sections })
}

/// A base layer (`base.jsonc`): one flat object of default values shared by every theme.
pub fn parse_base(text: &str) -> Result<Section> {
    let v = parse_jsonc(text)?;
    Ok(flat(v.as_object().ok_or_else(|| Error::msg("theme base is not an object"))?))
}

pub struct Layers<'a> {
    pub base: Option<&'a Section>,
    pub defaults: Option<&'a ThemeDoc>,
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub scheme: Scheme,
    pub sections: BTreeMap<String, Section>,
    /// Problems in values the theme file itself defines; inherited values that fail are skipped silently.
    pub warnings: Vec<String>,
}

fn eval_section<'a>(scope: &Section, keys: impl Iterator<Item = &'a String>) -> (Section, Vec<(String, String)>) {
    let ev = Evaluator::new(scope);
    let (mut out, mut errs) = (Section::new(), Vec::new());
    for k in keys {
        match ev.value(k) {
            Ok(v) => {
                out.insert(k.clone(), v.css());
            }
            Err(e) => errs.push((k.clone(), e)),
        }
    }
    (out, errs)
}

pub fn resolve(theme: &ThemeDoc, layers: &Layers) -> Resolved {
    let mut raw: BTreeMap<String, Section> = BTreeMap::new();
    if let Some(base) = layers.base {
        raw.entry("root".into()).or_default().extend(base.clone());
    }
    for doc in [layers.defaults, Some(theme)].into_iter().flatten() {
        for (sec, vals) in &doc.sections {
            raw.entry(sec.clone()).or_default().extend(vals.clone());
        }
    }
    let own: HashSet<(&str, &str)> = theme.sections.iter().flat_map(|(s, m)| m.keys().map(move |k| (s.as_str(), k.as_str()))).collect();
    let mut warnings = Vec::new();
    let mut note = |section: &str, errs: Vec<(String, String)>| {
        warnings.extend(errs.into_iter().filter(|(k, _)| own.contains(&(section, k.as_str()))).map(|(k, e)| format!("{section}.{k}: {e}")));
    };
    let root_raw = raw.remove("root").unwrap_or_default();
    let (root, errs) = eval_section(&root_raw, root_raw.keys());
    note("root", errs);
    let mut sections = BTreeMap::new();
    for (sec, vals) in raw {
        let mut scope = root.clone();
        scope.extend(vals.clone());
        let (resolved, errs) = eval_section(&scope, vals.keys());
        note(&sec, errs);
        sections.insert(sec, resolved);
    }
    sections.insert("root".into(), root);
    Resolved { name: theme.name.clone(), scheme: theme.scheme, sections, warnings }
}

// ---------------------------------------------------------------- semantic tokens

/// Lightness is nudged away from the backgrounds until the colour reaches `min` contrast with all of them.
fn readable(c: Rgba, bgs: &[Rgba], min: f64) -> Rgba {
    let worst = |c: Rgba| bgs.iter().map(|b| contrast(c, *b)).fold(f64::MAX, f64::min);
    if worst(c) >= min {
        return c;
    }
    let darker = bgs.iter().map(|b| b.luminance()).sum::<f64>() / bgs.len() as f64 > 0.4;
    let (h, s, mut l) = c.hsl();
    for _ in 0..50 {
        l = (l + if darker { -2.0 } else { 2.0 }).clamp(0.0, 100.0);
        let t = Rgba::from_hsl(h, s, l, c.a).rounded();
        if worst(t) >= min || l <= 0.0 || l >= 100.0 {
            return t;
        }
    }
    c
}

struct Fallback {
    app: u32,
    toolbar: u32,
    panels: [u32; 3],
    text: u32,
    strong: u32,
    muted: u32,
    faint: u32,
    accent: u32,
    add: u32,
    del: u32,
    modified: u32,
    conflict: u32,
    moved: u32,
    lanes: [u32; 12],
}

const FALLBACK_DARK: Fallback = Fallback {
    app: 0x131518,
    toolbar: 0x0f1114,
    panels: [0x191c20, 0x1f2328, 0x262b31],
    text: 0xe7e9ec,
    strong: 0xffffff,
    muted: 0x9ba3ad,
    faint: 0x6a727c,
    accent: 0xd4a24c,
    add: 0x6cc48a,
    del: 0xe0625a,
    modified: 0x6fa8dc,
    conflict: 0xe59a4b,
    moved: 0xb39dff,
    lanes: [0x5aa2e8, 0x3db8a5, 0xb88beb, 0xee7b55, 0xa9d6f5, 0xa8d45f, 0xe7648f, 0x4fc3d9, 0xd96fc8, 0x94a3b8, 0x6f7df0, 0x5fd0a0],
};

const FALLBACK_LIGHT: Fallback = Fallback {
    app: 0xf3f5f7,
    toolbar: 0xe8ecf0,
    panels: [0xffffff, 0xeef1f4, 0xe4e8ec],
    text: 0x1d232b,
    strong: 0x0b0f14,
    muted: 0x5b6672,
    faint: 0x8d96a1,
    accent: 0x9a6b18,
    add: 0x2e8b57,
    del: 0xc0392b,
    modified: 0x2f6fb1,
    conflict: 0xb9661e,
    moved: 0x6f4fd0,
    lanes: [0x2b6cb8, 0x1f8f63, 0xc23a68, 0x4f8fd0, 0xb13fa3, 0x5f7189, 0x3f4fd0, 0x5e8a1e, 0x1c8aa3, 0x7b4fc4, 0x17877a, 0xc4502a],
};

fn hex(v: u32) -> Rgba {
    Rgba::from_u8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// White or near-black, whichever reads better on `bg`.
fn ink_for(bg: Rgba) -> Rgba {
    let (white, dark) = (hex(0xffffff), hex(0x14161a));
    if contrast(white, bg) >= contrast(dark, bg) {
        white
    } else {
        dark
    }
}

/// CSS custom properties for the UI: our semantic tokens plus the shadcn ones derived from them.
///
/// A token comes from the optional `berserker` section (same name as the token) first, then from the
/// standard theme keys named below. Status colours taken from standard keys are lightened or darkened until
/// they read on the panel backgrounds, because many theme files tune them for dark backgrounds only.
pub fn css_vars(res: &Resolved) -> BTreeMap<String, String> {
    let fb = if res.scheme == Scheme::Dark { &FALLBACK_DARK } else { &FALLBACK_LIGHT };
    let (root, ext) = (res.sections.get("root"), res.sections.get("berserker"));
    let get = |sec: Option<&Section>, key: &str| sec.and_then(|s| s.get(key)).and_then(|v| Rgba::parse(v));
    let opt = |name: &str, keys: &[&str]| get(ext, name).or_else(|| keys.iter().find_map(|k| get(root, k)));
    let tok = |name: &str, keys: &[&str], fallback: u32| opt(name, keys).unwrap_or_else(|| hex(fallback));

    let app = tok("app-bg", &["app__bg0"], fb.app);
    let toolbar = tok("toolbar-bg", &["toolbar__bg0"], fb.toolbar);
    let panel = tok("panel-bg", &["panel__bg0"], fb.panels[0]);
    let panel2 = tok("panel-bg-2", &["panel__bg1"], fb.panels[1]);
    let panel3 = tok("panel-bg-3", &["panel__bg2"], fb.panels[2]);
    // Theme files often write text as white or black with alpha; flattened onto the canvas it behaves the same
    // but stays opaque where shadcn uses the foreground as a surface (tooltips) or mixes it for borders.
    let text = tok("text", &["text-normal", "text-selected"], fb.text).over(app);
    let strong = tok("text-strong", &["text-selected"], fb.strong).over(app);
    let muted = tok("text-muted", &["text-secondary"], fb.muted).over(app);
    let faint = tok("text-faint", &["text-disabled"], fb.faint).over(app);
    let border = tok("border", &["section-border", "panel-border"], if res.scheme == Scheme::Dark { 0x24272b } else { 0xd5d9de });
    let row_hover = opt("row-hover", &["hover-row"]).unwrap_or_else(|| strong.with_alpha(0.06));
    let row_selected = opt("row-selected", &["selected-row"]).unwrap_or_else(|| strong.with_alpha(0.14));
    let scroll = opt("scroll-thumb", &["scroll-thumb-bg"]).unwrap_or_else(|| strong.with_alpha(0.15));

    let bgs = [app, panel];
    let status = |name: &str, keys: &[&str], fallback: u32| {
        let c = tok(name, keys, fallback);
        if get(ext, name).is_some() { c } else { readable(c, &bgs, 3.0) }
    };
    let accent = status("accent", &["text-accent", "link-color"], fb.accent);
    let ink = get(ext, "accent-ink").unwrap_or_else(|| ink_for(accent));
    // Stock buttons are a faint tint; a theme that paints them solid is choosing its brand.
    let primary = get(ext, "primary").or_else(|| get(root, "primary-bg").filter(|c| c.a >= 0.9)).unwrap_or(accent);
    let primary_ink = if primary == accent { ink } else { ink_for(primary) };
    let add = status("add", &["green"], fb.add);
    let del = status("del", &["red"], fb.del);
    let modified = status("mod", &["ltblue", "blue"], fb.modified);
    let conflict = status("conflict", &["orange"], fb.conflict);
    let moved = status("move", &["pull-request-merged-color", "purple"], fb.moved);

    let mut lanes: Vec<Rgba> = Vec::with_capacity(12);
    for i in 0..12 {
        let c = get(ext, &format!("lane-{i}")).or_else(|| get(root, &format!("graph-color-{i}"))).unwrap_or_else(|| match i {
            10 if !lanes.is_empty() => hue_shift(lanes[1], 35.0),
            11 if !lanes.is_empty() => hue_shift(lanes[8], 33.0),
            _ => hex(fb.lanes[i]),
        });
        lanes.push(c);
    }

    let mut v: BTreeMap<String, String> = BTreeMap::new();
    let mut put = |name: &str, c: Rgba| {
        v.insert(format!("--{name}"), c.css());
    };
    for (name, c) in [
        ("app-bg", app),
        ("toolbar-bg", toolbar),
        ("panel-bg", panel),
        ("panel-bg-2", panel2),
        ("panel-bg-3", panel3),
        ("text", text),
        ("text-strong", strong),
        ("text-muted", muted),
        ("text-faint", faint),
        ("border", border),
        ("accent", accent),
        ("accent-ink", ink),
        ("row-hover", row_hover),
        ("row-selected", row_selected),
        ("add", add),
        ("del", del),
        ("mod", modified),
        ("conflict", conflict),
        ("move", moved),
        ("scroll-thumb", scroll),
        ("scroll-thumb-hover", scroll.with_alpha((scroll.a * 2.0).min(1.0))),
        // shadcn tokens; its "accent" role (hover surface) is `--hover` because `--accent` is our brand colour
        ("background", app),
        ("foreground", text),
        ("card", panel),
        ("card-foreground", text),
        ("popover", panel2),
        ("popover-foreground", text),
        ("primary", primary),
        ("primary-foreground", primary_ink),
        ("secondary", panel3),
        ("secondary-foreground", text),
        ("muted", panel3),
        ("muted-foreground", muted),
        ("hover", row_hover),
        ("accent-foreground", strong),
        ("destructive", del),
        ("input", strong.with_alpha(0.16)),
        ("ring", accent.with_alpha(0.6)),
    ] {
        put(name, c);
    }
    for (i, c) in lanes.into_iter().enumerate() {
        put(&format!("lane-{i}"), c);
        put(&format!("lane-{i}-ink"), ink_for(c));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(scope: &[(&str, &str)], expr: &str) -> String {
        let map: Section = scope.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Evaluator::new(&map).eval(expr).unwrap_or_else(|e| panic!("{expr}: {e}")).css()
    }

    fn doc(text: &str) -> ThemeDoc {
        parse_theme(text).unwrap()
    }

    #[test]
    fn jsonc_comments_and_trailing_commas() {
        let src = "\u{feff}{\n  // line comment with \"quotes\" and a , comma\n  \"url\": \"http://x.test/a//b\", /* block\n comment */\n  \"list\": [1, 2, ],\n  \"nested\": { \"k\": \"v\\\"//still string\", },\n}\n";
        let v = parse_jsonc(src).unwrap();
        assert_eq!(v["url"], "http://x.test/a//b");
        assert_eq!(v["list"], serde_json::json!([1, 2]));
        assert_eq!(v["nested"]["k"], "v\"//still string");
        assert!(parse_jsonc("{ \"a\": 1 \"b\": 2 }").is_err());
        assert_eq!(strip_jsonc("// c\n{}").lines().count(), 2, "newlines survive so error positions stay right");
    }

    #[test]
    fn colour_literals_and_css_forms() {
        for (src, css) in [
            ("#FFF", "#ffffff"),
            ("#1C1E23", "#1c1e23"),
            ("#f008", "rgba(255,0,0,0.533)"),
            ("#00000033", "rgba(0,0,0,0.2)"),
            ("transparent", "rgba(0,0,0,0)"),
            ("YellowGreen", "#9acd32"),
            ("rgba(0,0,0,.5)", "rgba(0,0,0,0.5)"),
            ("rgba(255, 255, 255, 0.6)", "rgba(255,255,255,0.6)"),
            ("rgb(100%, 0%, 0%)", "#ff0000"),
            ("rgb(255 128 0 / 50%)", "rgba(255,128,0,0.5)"),
            ("hsl(120, 100%, 50%)", "#00ff00"),
            ("hsla(240, 100%, 50%, 0.25)", "rgba(0,0,255,0.25)"),
        ] {
            assert_eq!(Rgba::parse(src).unwrap().css(), css, "{src}");
        }
        assert!(Rgba::parse("none").is_none() && Rgba::parse("#12345").is_none() && Rgba::parse("1rem").is_none());
    }

    #[test]
    fn named_colours_are_sorted_and_complete() {
        assert!(NAMED.windows(2).all(|w| w[0].0 < w[1].0), "binary search needs a sorted table");
        assert_eq!(NAMED.len(), 148);
    }

    #[test]
    fn less_functions_match_the_colour_library() {
        let scope = [("app", "#1C1E23")];
        assert_eq!(eval(&scope, "lighten(@app, 5%)"), "#272a31");
        assert_eq!(eval(&scope, "lighten(lighten(@app, 5%), 5%)"), "#32363f");
        assert_eq!(eval(&scope, "lighten(saturate(@app, 3%), 6%)"), "#2a2d34");
        assert_eq!(eval(&scope, "darken(@app, 4%)"), "#131418");
        assert_eq!(eval(&scope, "mixLess(#f2ca33, @app, 50%)"), "#87742b");
        assert_eq!(eval(&scope, "mixLess(#cd0101, @app, 25%)"), "#48171b");
        assert_eq!(eval(&scope, "desaturate(#15a0bf, 20%)"), "#2695ae");
        assert_eq!(eval(&scope, "lighten(#6eb5ff, 6%)"), "#8dc5ff");
        assert_eq!(eval(&scope, "fade(#FFFFFF, 75%)"), "rgba(255,255,255,0.75)");
        assert_eq!(eval(&scope, "fade(@app, 8%)"), "rgba(28,30,35,0.08)");
        assert_eq!(eval(&scope, "lighten(#ffffff, 20%)"), "#ffffff", "lightness is clamped");
    }

    #[test]
    fn mix_weights_the_second_colour_and_mixless_the_first() {
        assert_eq!(eval(&[], "mix(#000000, #ffffff, 25%)"), "#404040");
        assert_eq!(eval(&[], "mixLess(#000000, #ffffff, 25%)"), "#bfbfbf");
        assert_eq!(eval(&[], "mix(#000000, #ffffff)"), "#808080");
        assert_eq!(eval(&[], "mix(rgba(0,0,0,0), #ffffff, 50%)"), "rgba(255,255,255,0.502)");
    }

    #[test]
    fn less_extras() {
        assert_eq!(eval(&[], "fadein(rgba(0,0,0,0.2), 30%)"), "rgba(0,0,0,0.5)");
        assert_eq!(eval(&[], "fadeout(#ffffff, 25%)"), "rgba(255,255,255,0.75)");
        assert_eq!(eval(&[], "spin(hsl(0, 100%, 50%), 120)"), "#00ff00");
        assert_eq!(eval(&[], "spin(#0669f7, 35)"), "#3006f7");
        assert_eq!(eval(&[], "tint(#000000, 25%)"), "#404040");
        assert_eq!(eval(&[], "shade(#ffffff, 25%)"), "#bfbfbf");
        assert_eq!(eval(&[], "contrast(#ffffff)"), "#000000");
        assert_eq!(eval(&[], "contrast(#111111)"), "#ffffff");
        assert_eq!(eval(&[], "contrast(#111111, #ff0000, #00ff00)"), "#00ff00");
        assert_eq!(eval(&[], "greyscale(#ff0000)"), "#808080");
        assert_eq!(eval(&[("c", "#336699")], "rgba(@c, 0.5)"), "rgba(51,102,153,0.5)");
    }

    #[test]
    fn non_colours_pass_through() {
        for v in [".5rem", "1.0", "1.2rem", "none", "var(--text-normal)", "calc(var(--a, 0px) - var(--b, 1px))", "'Open Sans', Arial, sans-serif !important", "flex-grow 250ms ease-in-out", "62.5%", "linear-gradient(@a, @b)", "rgba(var(--x), 0.5)"] {
            assert_eq!(eval(&[], v), v);
        }
        assert_eq!(eval(&[], "22px"), "22px");
    }

    #[test]
    fn references_chains_cycles_and_unknowns() {
        let map: Section = [("a", "@b"), ("b", "lighten(@c, 5%)"), ("c", "#1C1E23"), ("x", "@y"), ("y", "@x"), ("z", "@nowhere"), ("dot", "@.hidden"), (".hidden", "#abcdef"), ("same", "mix(@c, @c, 50%)")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let ev = Evaluator::new(&map);
        assert_eq!(ev.value("a").unwrap().css(), "#272a31");
        assert!(ev.value("x").unwrap_err().contains("circular"));
        assert!(ev.value("y").unwrap_err().contains("circular"));
        assert!(ev.value("z").unwrap_err().contains("not defined"));
        assert_eq!(ev.value("dot").unwrap().css(), "#abcdef");
        assert_eq!(ev.value("same").unwrap().css(), "#1c1e23", "using one variable twice is not a cycle");
    }

    #[test]
    fn hostile_nesting_fails_instead_of_overflowing() {
        let chain: Section = (0..5000).map(|i| (format!("a{i}"), format!("@a{}", i + 1))).collect();
        assert!(Evaluator::new(&chain).value("a0").unwrap_err().contains("nested too deeply"));
        let deep = format!("{}#fff{}", "lighten(".repeat(5000), ", 1%)".repeat(5000));
        assert!(Evaluator::new(&Section::new()).eval(&deep).is_err());
        let long: Section = (0..150).map(|i| (format!("b{i}"), format!("@b{}", i + 1))).chain([("b150".to_string(), "#123456".to_string())]).collect();
        assert_eq!(Evaluator::new(&long).value("b0").unwrap().css(), "#123456", "ordinary chains are fine");
    }

    const BASE: &str = r##"{
      // flat defaults
      "link-color": "#40c5ec",
      "success-bg": "fade(@green, 20%)",
      "needs-missing": "fade(@nope, 20%)",
      "font-size": "62.5%",
    }"##;

    const DEFAULT_DARK: &str = r##"{
      "meta": { "name": "Default Dark", "scheme": "dark" },
      "themeValues": {
        "root": { "green": "#5CB85C", "app__bg0": "#1C1E23", "panel__bg0": "lighten(@app__bg0, 5%)", ".text-color": "#FFFFFF", "text-normal": "fade(@.text-color, 75%)" },
        "toolbar": { "text-normal": "rgba(255,255,255,.9)", "btn-text": "var(--text-normal)" },
      }
    }"##;

    #[test]
    fn layers_merge_base_defaults_and_theme() {
        let base = parse_base(BASE).unwrap();
        let defaults = doc(DEFAULT_DARK);
        let theme = doc(r##"{ "meta": { "name": "Mine", "scheme": "dark" }, "themeValues": {
            "root": { "green": "#00ff00", "app__bg0": "#000000", "bad": "fade(@missing, 1%)" },
            "toolbar": { "btn-hover": "@text-normal" } } }"##);
        let r = resolve(&theme, &Layers { base: Some(&base), defaults: Some(&defaults) });
        let root = &r.sections["root"];
        assert_eq!(root["success-bg"], "rgba(0,255,0,0.2)", "theme values feed the base's references");
        assert_eq!(root["panel__bg0"], "#0d0d0d", "defaults re-evaluate against the theme's app__bg0");
        assert_eq!(root["text-normal"], "rgba(255,255,255,0.75)");
        assert_eq!(root["font-size"], "62.5%");
        assert!(!root.contains_key("needs-missing") && !root.contains_key("bad"));
        let toolbar = &r.sections["toolbar"];
        assert_eq!(toolbar["text-normal"], "rgba(255,255,255,0.9)");
        assert_eq!(toolbar["btn-hover"], "rgba(255,255,255,0.9)", "toolbar references see the toolbar override");
        assert_eq!(toolbar["btn-text"], "var(--text-normal)");
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert!(r.warnings[0].starts_with("root.bad:"), "inherited failures stay silent: {:?}", r.warnings);
    }

    #[test]
    fn theme_documents_are_validated() {
        assert!(parse_theme(r#"{ "meta": { "name": "x", "scheme": "blue" }, "themeValues": {} }"#).is_err());
        assert!(parse_theme(r#"{ "meta": { "scheme": "dark" }, "themeValues": {} }"#).is_err());
        assert!(parse_theme(r#"{ "meta": { "name": "x", "scheme": "dark" } }"#).is_err());
        let d = doc(r#"{ "meta": { "name": " Spaced ", "scheme": "LIGHT" }, "themeValues": { "root": { "n": 3, "b": true, "arr": [1], "__proto__": "x" } } }"#);
        assert_eq!((d.name.as_str(), d.scheme), ("Spaced", Scheme::Light));
        assert_eq!(d.sections["root"].len(), 2);
    }

    const MINI_DARK: &str = r##"{
      "meta": { "name": "Mini", "scheme": "dark" },
      "themeValues": { "root": {
        "red": "#D9413D", "orange": "#DE9B43", "green": "#5CB85C", "ltblue": "#5bc0de", "blue": "#4D88FF", "purple": "#c517b6",
        "app__bg0": "#1C1E23", "toolbar__bg0": "lighten(saturate(@app__bg0, 3%), 6%)",
        "panel__bg0": "lighten(@app__bg0, 5%)", "panel__bg1": "lighten(@panel__bg0, 5%)", "panel__bg2": "lighten(@panel__bg1, 5%)",
        "section-border": "fade(#FFFFFF, 8%)", ".text-color": "#FFFFFF", "text-selected": "@.text-color",
        "text-normal": "fade(@.text-color, 75%)", "text-secondary": "fade(@.text-color, 60%)", "text-disabled": "fade(@.text-color, 40%)",
        "text-accent": "#93A9EC", "hover-row": "fade(@blue, 10%)", "selected-row": "fade(@blue, 20%)", "scroll-thumb-bg": "rgba(255,255,255,0.15)",
        "graph-color-0": "#15a0bf", "graph-color-1": "#0669f7", "graph-color-2": "#8e00c2", "graph-color-3": "#c517b6", "graph-color-4": "#d90171",
        "graph-color-5": "#cd0101", "graph-color-6": "#f25d2e", "graph-color-7": "#f2ca33", "graph-color-8": "#7bd938", "graph-color-9": "#2ece9d",
        "pull-request-merged-color": "#a371f7"
      } }
    }"##;

    #[test]
    fn tokens_from_a_standard_theme_file() {
        let r = resolve(&doc(MINI_DARK), &Layers { base: None, defaults: None });
        let v = css_vars(&r);
        for (k, want) in [
            ("--app-bg", "#1c1e23"),
            ("--toolbar-bg", "#2a2d34"),
            ("--panel-bg", "#272a31"),
            ("--panel-bg-2", "#32363f"),
            ("--panel-bg-3", "#3d424d"),
            ("--text", "#c6c7c8"),
            ("--text-muted", "#a4a5a7"),
            ("--text-faint", "#77787b"),
            ("--border", "rgba(255,255,255,0.08)"),
            ("--accent", "#93a9ec"),
            ("--accent-ink", "#14161a"),
            ("--row-hover", "rgba(77,136,255,0.1)"),
            ("--row-selected", "rgba(77,136,255,0.2)"),
            ("--add", "#5cb85c"),
            ("--del", "#d9413d"),
            ("--mod", "#5bc0de"),
            ("--conflict", "#de9b43"),
            ("--move", "#a371f7"),
            ("--lane-0", "#15a0bf"),
            ("--lane-9", "#2ece9d"),
            ("--lane-10", "#3006f7"),
            ("--lane-11", "#38d94e"),
            ("--lane-2-ink", "#ffffff"),
            ("--lane-7-ink", "#14161a"),
            ("--background", "#1c1e23"),
            ("--card", "#272a31"),
            ("--popover", "#32363f"),
            ("--primary", "#93a9ec"),
            ("--hover", "rgba(77,136,255,0.1)"),
            ("--destructive", "#d9413d"),
        ] {
            assert_eq!(v[k], want, "{k}");
        }
        assert_eq!(v.keys().filter(|k| k.starts_with("--lane-") && !k.ends_with("-ink")).count(), 12);
        assert!(v["--scroll-thumb-hover"].starts_with("rgba(255,255,255,0.3"));
    }

    #[test]
    fn berserker_section_overrides_tokens() {
        let mut d = doc(MINI_DARK);
        d.sections.insert("berserker".into(), [("accent", "#d4a24c"), ("accent-ink", "@black"), ("lane-3", "#010203"), ("black", "#000000"), ("del", "#ff0000")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        let v = css_vars(&resolve(&d, &Layers { base: None, defaults: None }));
        assert_eq!(v["--accent"], "#d4a24c");
        assert_eq!(v["--accent-ink"], "#000000");
        assert_eq!(v["--lane-3"], "#010203");
        assert_eq!(v["--del"], "#ff0000");
        assert_eq!(v["--primary-foreground"], "#000000");
    }

    #[test]
    fn solid_primary_buttons_are_the_theme_brand() {
        let faint = MINI_DARK.replace(r#""root": {"#, r##""root": { "primary-bg": "fade(#3F36BA, 20%)","##);
        let v = css_vars(&resolve(&doc(&faint), &Layers { base: None, defaults: None }));
        assert_eq!(v["--primary"], v["--accent"], "a faint tint keeps the accent");
        let solid = MINI_DARK.replace(r#""root": {"#, r##""root": { "primary-bg": "#3F36BA","##);
        let v = css_vars(&resolve(&doc(&solid), &Layers { base: None, defaults: None }));
        assert_eq!(v["--primary"], "#3f36ba");
        assert_eq!(v["--primary-foreground"], "#ffffff");
    }

    #[test]
    fn light_themes_get_readable_status_colours() {
        let light = MINI_DARK.replace(r#""scheme": "dark""#, r#""scheme": "light""#).replace(r##""app__bg0": "#1C1E23""##, r##""app__bg0": "#fcfcfc""##).replace(r##""panel__bg0": "lighten(@app__bg0, 5%)""##, r##""panel__bg0": "#F3F3F3""##);
        let v = css_vars(&resolve(&doc(&light), &Layers { base: None, defaults: None }));
        let bg = Rgba::parse(&v["--panel-bg"]).unwrap();
        for k in ["--mod", "--conflict", "--add", "--accent", "--move"] {
            let c = Rgba::parse(&v[k]).unwrap();
            assert!(contrast(c, bg) >= 3.0, "{k} {} on {}", v[k], v["--panel-bg"]);
        }
        assert_ne!(v["--mod"], "#5bc0de", "the dark theme's light blue is darkened on a light background");
        assert!(contrast(Rgba::parse(&v["--primary-foreground"]).unwrap(), Rgba::parse(&v["--primary"]).unwrap()) >= 4.5, "ink stays legible on the accent");
        assert_eq!(v["--lane-0"], "#15a0bf", "graph lanes are the theme's own and stay untouched");
    }

    #[test]
    fn missing_values_fall_back_to_the_house_palette() {
        let r = resolve(&doc(r#"{ "meta": { "name": "Empty", "scheme": "light" }, "themeValues": {} }"#), &Layers { base: None, defaults: None });
        let v = css_vars(&r);
        assert_eq!(v["--app-bg"], "#f3f5f7");
        assert_eq!(v["--accent"], "#9a6b18");
        assert_eq!(v["--lane-0"], "#2b6cb8");
        assert_eq!(v.keys().filter(|k| k.starts_with("--lane-") && !k.ends_with("-ink")).count(), 12);
    }

    #[test]
    fn contrast_ratio_matches_wcag() {
        let (w, b) = (Rgba::from_u8(255, 255, 255), Rgba::from_u8(0, 0, 0));
        assert!((contrast(w, b) - 21.0).abs() < 1e-9);
        assert!((contrast(b, b) - 1.0).abs() < 1e-9);
        assert!((contrast(w.with_alpha(0.5), b) - contrast(Rgba::from_u8(128, 128, 128), b)).abs() < 0.05, "alpha composites over the background first");
    }
}
