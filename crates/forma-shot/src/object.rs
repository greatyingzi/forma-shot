//! Declarative object descriptions: elements + parameters + arithmetic.
//!
//! This is the whole "asset format": users write JSON, forma-shot expands it into
//! a forma program and renders it. Presets are just a handful of these files.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Val {
    Num(f64),
    Expr(String),
}

impl Val {
    fn eval(&self, params: &BTreeMap<String, f64>) -> Result<f64, String> {
        match self {
            Val::Num(n) => Ok(*n),
            Val::Expr(s) => eval_expr(s, params),
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct Elem {
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub size: Option<Vec<Val>>,
    #[serde(default)]
    pub r: Option<Val>,
    #[serde(default)]
    pub r2: Option<Val>,
    #[serde(default)]
    pub h: Option<Val>,
    #[serde(default)]
    pub segs: Option<u32>,
    #[serde(default)]
    pub at: Option<Vec<Val>>,
    #[serde(default)]
    pub rot: Option<Vec<Val>>,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub mirror_x: Option<bool>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ObjectDesc {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, f64>,
    pub elements: Vec<Elem>,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                i += 1;
            }
            let t: String = cs[start..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("bad number: {}", t))?));
        } else if c as u32 == 36 {
            i += 1; // parameter sigil, skipped
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_' || cs[i] == '.') {
                i += 1;
            }
            out.push(Tok::Ident(cs[start..i].iter().collect()));
        } else if c == '+' || c == '-' || c == '*' || c == '/' {
            out.push(Tok::Op(c));
            i += 1;
        } else if c == '(' {
            out.push(Tok::LParen);
            i += 1;
        } else if c == ')' {
            out.push(Tok::RParen);
            i += 1;
        } else {
            return Err(format!("unexpected character: {}", c));
        }
    }
    Ok(out)
}

fn eval_expr(src: &str, params: &BTreeMap<String, f64>) -> Result<f64, String> {
    let toks = tokenize(src)?;
    let mut i = 0usize;
    let v = parse_sum(&toks, &mut i, params)?;
    if i != toks.len() {
        return Err(format!("trailing tokens in: {}", src));
    }
    Ok(v)
}

fn parse_sum(toks: &[Tok], i: &mut usize, p: &BTreeMap<String, f64>) -> Result<f64, String> {
    let mut v = parse_prod(toks, i, p)?;
    while *i < toks.len() {
        match toks[*i] {
            Tok::Op('+') => {
                *i += 1;
                v += parse_prod(toks, i, p)?;
            }
            Tok::Op('-') => {
                *i += 1;
                v -= parse_prod(toks, i, p)?;
            }
            _ => break,
        }
    }
    Ok(v)
}

fn parse_prod(toks: &[Tok], i: &mut usize, p: &BTreeMap<String, f64>) -> Result<f64, String> {
    let mut v = parse_atom(toks, i, p)?;
    while *i < toks.len() {
        match toks[*i] {
            Tok::Op('*') => {
                *i += 1;
                v *= parse_atom(toks, i, p)?;
            }
            Tok::Op('/') => {
                *i += 1;
                let d = parse_atom(toks, i, p)?;
                if d.abs() < 1e-12 {
                    return Err("division by zero".into());
                }
                v /= d;
            }
            _ => break,
        }
    }
    Ok(v)
}

fn parse_atom(toks: &[Tok], i: &mut usize, p: &BTreeMap<String, f64>) -> Result<f64, String> {
    if *i >= toks.len() {
        return Err("unexpected end of expression".into());
    }
    match &toks[*i] {
        Tok::Num(n) => {
            *i += 1;
            Ok(*n)
        }
        Tok::Op('-') => {
            *i += 1;
            Ok(-parse_atom(toks, i, p)?)
        }
        Tok::Ident(name) => {
            *i += 1;
            p.get(name)
                .copied()
                .ok_or_else(|| format!("unknown parameter: {}", name))
        }
        Tok::LParen => {
            *i += 1;
            let v = parse_sum(toks, i, p)?;
            if *i < toks.len() && toks[*i] == Tok::RParen {
                *i += 1;
                Ok(v)
            } else {
                Err("missing )".into())
            }
        }
        t => Err(format!("unexpected token: {:?}", t)),
    }
}

fn f(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

pub fn to_forma(desc: &ObjectDesc) -> Result<String, String> {
    let mut parts: Vec<String> = Vec::new();
    let mut idx = 0usize;
    for e in &desc.elements {
        if let Some(w) = &e.when {
            if eval_expr(w, &desc.params)?.abs() < 1e-9 {
                continue;
            }
        }
        let at: Vec<f64> = match &e.at {
            Some(v) if v.len() == 3 => vec![
                v[0].eval(&desc.params)?,
                v[1].eval(&desc.params)?,
                v[2].eval(&desc.params)?,
            ],
            Some(_) => return Err(format!("{}: at needs 3 values", desc.id)),
            None => vec![0.0, 0.0, 0.0],
        };
        let rot: Option<Vec<f64>> = match &e.rot {
            Some(v) if v.len() == 3 => Some(vec![
                v[0].eval(&desc.params)?,
                v[1].eval(&desc.params)?,
                v[2].eval(&desc.params)?,
            ]),
            Some(_) => return Err(format!("{}: rot needs 3 values", desc.id)),
            None => None,
        };
        let mut variants = vec![at.clone()];
        if e.mirror_x.unwrap_or(false) {
            variants.push(vec![-at[0], at[1], at[2]]);
        }
        for a in variants {
            let mut prim = match e.ty.as_str() {
                "box" => {
                    let s = e.size.as_ref().ok_or("box needs size")?;
                    if s.len() != 3 {
                        return Err("box size needs 3 values".into());
                    }
                    format!(
                        "box({},{},{}, at=({},{},{}))",
                        f(s[0].eval(&desc.params)?),
                        f(s[1].eval(&desc.params)?),
                        f(s[2].eval(&desc.params)?),
                        f(a[0]), f(a[1]), f(a[2])
                    )
                }
                "cyl" => {
                    let r = e.r.as_ref().ok_or("cyl needs r")?.eval(&desc.params)?;
                    let h = e.h.as_ref().ok_or("cyl needs h")?.eval(&desc.params)?;
                    format!(
                        "cyl({},{},segs={}, at=({},{},{}))",
                        f(r), f(h), e.segs.unwrap_or(20), f(a[0]), f(a[1]), f(a[2])
                    )
                }
                "cone" => {
                    let r = e.r.as_ref().ok_or("cone needs r")?.eval(&desc.params)?;
                    let r2 = match &e.r2 {
                        Some(v) => v.eval(&desc.params)?,
                        None => 0.0,
                    };
                    let h = e.h.as_ref().ok_or("cone needs h")?.eval(&desc.params)?;
                    format!(
                        "cone({},{},{}, at=({},{},{}))",
                        f(r), f(r2), f(h), f(a[0]), f(a[1]), f(a[2])
                    )
                }
                "sphere" => {
                    let r = e.r.as_ref().ok_or("sphere needs r")?.eval(&desc.params)?;
                    format!("sphere({}, at=({},{},{}))", f(r), f(a[0]), f(a[1]), f(a[2]))
                }
                "torus" => {
                    let r = e.r.as_ref().ok_or("torus needs r")?.eval(&desc.params)?;
                    let r2 = e.r2.as_ref().ok_or("torus needs r2")?.eval(&desc.params)?;
                    format!("torus({},{}, at=({},{},{}))", f(r), f(r2), f(a[0]), f(a[1]), f(a[2]))
                }
                other => return Err(format!("unknown element type: {}", other)),
            };
            if let Some(r) = &rot {
                prim.push_str(&format!(" | rot({},{},{})", f(r[0]), f(r[1]), f(r[2])));
            }
            parts.push(format!("p{} = {}", idx, prim));
            idx += 1;
        }
    }
    if parts.is_empty() {
        return Err(format!("{}: description produced no geometry", desc.id));
    }
    let mut out = parts.join("\n");
    let names: Vec<String> = (0..idx).map(|i| format!("p{}", i)).collect();
    out.push_str(&format!("\n{} = {}", desc.id, names[0]));
    for n in &names[1..] {
        out.push_str(&format!(" | add({})", n));
    }
    out.push('\n');
    Ok(out)
}
