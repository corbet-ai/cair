//! Run a model over a file of cases and compare with recorded answers.
//!
//! ```sh
//! cargo run --release -p cdcs --features onnx,gguf --example reproduce -- \
//!     --models DIR [--fetch] [--model fp32|q8|tdec] [--threads N] \
//!     [--reference answers.jsonl] [--answers out.jsonl] cases.jsonl...
//! ```
//!
//! `fp32` and `q8` need the feature `onnx`, `tdec` the feature `gguf`.
//! `--answers` writes one line per case in the form of a reference line.
//!
//! A case is one JSON object per line: `id`, `lang` (`en`, `de`), `kind`
//! (`choice`, `score`, `noul` = yes/no), `state`, `question`, `options`
//! (names; `true`/`false` for `noul`), `answer` and optionally `descriptions`
//! (name to line). A reference line has `id` and `probs` (name to number).
//! Each file is reported on its own, so keep sets apart.

use cdcs::{Choice, Decider, Question};
use chws::{Pack, Selection, Store};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str().ok_or_else(|| format!("no {k:?} in {v}"))
}

/// The question of a case, and per option of the case the name in the answer.
fn question(c: &Value) -> Result<(Question, Vec<(String, String)>), String> {
    let options: Vec<String> = c["options"]
        .as_array()
        .ok_or("no options")?
        .iter()
        .map(|o| o.as_str().map(str::to_string).ok_or("option not a string"))
        .collect::<Result<_, _>>()?;
    let q = text(c, "question")?;
    if text(c, "kind")? == "noul" {
        let words = match text(c, "lang")? {
            "de" => ["ja", "nein"],
            _ => ["yes", "no"],
        };
        let keys = options
            .into_iter()
            .zip(["yes", "no"].map(str::to_string))
            .collect();
        let question = Question::YesNo {
            text: q.into(),
            words: Some(words.map(str::to_string)),
        };
        return Ok((question, keys));
    }
    let choices = options
        .iter()
        .map(|o| Choice::new(o, c["descriptions"][o].as_str().unwrap_or(o)))
        .collect();
    let keys = options.into_iter().map(|o| (o.clone(), o)).collect();
    Ok((Question::one_of(q, choices), keys))
}

#[derive(Default)]
struct Share {
    right: usize,
    of: usize,
}

fn lines(path: &str) -> Result<Vec<Value>, String> {
    std::fs::read_to_string(path)
        .map_err(|e| format!("{path}: {e}"))?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).map_err(|e| format!("{path}: {e}")))
        .collect()
}

type Opened = (Box<dyn Decider>, Selection);
type Open = Box<dyn Fn(&Store, usize) -> Result<Opened, String>>;

/// A model by the name on the command line: its files and how to open it.
fn model(name: &str) -> Result<(&'static str, &'static Pack, Open), String> {
    #[cfg(feature = "onnx")]
    {
        use cdcs::onnx::{HORIZON_SMALL_FP32, HORIZON_SMALL_Q8, Options, open};
        let onnx = match name {
            "fp32" => Some(&HORIZON_SMALL_FP32),
            "q8" => Some(&HORIZON_SMALL_Q8),
            _ => None,
        };
        if let Some(m) = onnx {
            let f = move |store: &Store, threads| {
                let options = Options {
                    threads,
                    ..Options::default()
                };
                let (d, s) = open(m, store, &options).map_err(|e| e.to_string())?;
                Ok((Box::new(d) as Box<dyn Decider>, s))
            };
            return Ok((m.id, &m.pack, Box::new(f)));
        }
    }
    #[cfg(feature = "gguf")]
    if name == "tdec" {
        use cdcs::gguf::{Options, T_DECISION_0_8B, open};
        let m = &T_DECISION_0_8B;
        let f = move |store: &Store, threads| {
            let options = Options {
                threads,
                ..Options::default()
            };
            let (d, s) = open(m, store, &options).map_err(|e| e.to_string())?;
            Ok((Box::new(d) as Box<dyn Decider>, s))
        };
        return Ok((m.id, &m.pack, Box::new(f)));
    }
    Err(format!("no model {name:?} with these features"))
}

fn load_reference(path: &str) -> Result<HashMap<String, Value>, String> {
    lines(path)?
        .into_iter()
        .map(|v| {
            let id = text(&v, "id")?.to_string();
            if !v["probs"].is_object() {
                return Err(format!("{path}: no \"probs\" object in {v}"));
            }
            Ok((id, v["probs"].clone()))
        })
        .collect()
}

fn main() -> Result<(), String> {
    let (mut models, mut reference, mut files) = (None, None, Vec::new());
    let (mut fetch, mut name, mut threads) = (false, "fp32".to_string(), 4);
    let mut answers = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--models" => models = Some(value()?),
            "--reference" => reference = Some(value()?),
            "--threads" => threads = value()?.parse().map_err(|e| format!("threads: {e}"))?,
            "--model" => name = value()?,
            "--answers" => answers = Some(value()?),
            "--fetch" => fetch = true,
            _ => files.push(a),
        }
    }
    let store = Store::at(models.ok_or("--models DIR is needed")?);
    let (id, pack, open) = model(&name)?;
    if fetch {
        store.fetch(pack).map_err(|e| e.to_string())?;
    }
    let before = Instant::now();
    let (decider, selection) = open(&store, threads)?;
    println!("model {id}");
    println!("{}", selection.why());
    println!("opened in {:.1} s", before.elapsed().as_secs_f64());

    let reference: HashMap<String, Value> = match reference {
        None => HashMap::new(),
        Some(p) => load_reference(&p)?,
    };
    let mut written = String::new();
    for file in files {
        let cases = lines(&file)?;
        let mut shares: BTreeMap<String, Share> = BTreeMap::new();
        let (mut brier, mut ms, mut conf) = (0.0, Vec::new(), Vec::new());
        let (mut compared, mut largest, mut other_top, mut failed) = (0, 0.0f64, 0, 0);
        for c in &cases {
            let (q, keys) = question(c)?;
            let answer = text(c, "answer")?;
            let start = Instant::now();
            let got = decider.decide(text(c, "state")?, &q);
            ms.push(start.elapsed().as_secs_f64() * 1e3);
            let right = match got {
                Err(e) => {
                    println!("{}: {e}", text(c, "id")?);
                    failed += 1;
                    brier += 1.0;
                    conf.push((1.0 / keys.len() as f64, false));
                    false
                }
                Ok(d) => {
                    let p: Vec<f64> = keys
                        .iter()
                        .map(|(_, name)| d.probability(name).ok_or("an option is missing"))
                        .collect::<Result<_, _>>()?;
                    if answers.is_some() {
                        let probs: serde_json::Map<String, Value> = keys
                            .iter()
                            .zip(&p)
                            .map(|((o, _), p)| (o.clone(), Value::from(*p)))
                            .collect();
                        let line = serde_json::json!({
                            "id": text(c, "id")?,
                            "probs": probs,
                            "ms": ms.last(),
                        });
                        written.push_str(&format!("{line}\n"));
                    }
                    let top = top(&p);
                    let right = keys[top].0 == answer;
                    brier += keys
                        .iter()
                        .zip(&p)
                        .map(|((o, _), p)| (p - f64::from(o == answer)).powi(2))
                        .sum::<f64>();
                    conf.push((p[top], right));
                    if let Some(r) = reference.get(text(c, "id")?) {
                        let r: Vec<f64> = keys
                            .iter()
                            .map(|(o, _)| r[o].as_f64().ok_or("a reference option is missing"))
                            .collect::<Result<_, _>>()?;
                        compared += 1;
                        other_top += usize::from(self::top(&r) != top);
                        for (a, b) in p.iter().zip(&r) {
                            largest = largest.max((a - b).abs());
                        }
                    }
                    right
                }
            };
            for key in [
                "all".into(),
                text(c, "lang")?.to_string(),
                text(c, "kind")?.into(),
            ] {
                let s = shares.entry(key).or_default();
                s.of += 1;
                s.right += usize::from(right);
            }
        }
        let n = cases.len() as f64;
        let ece: f64 = (0..10)
            .map(|b| {
                let bin = conf
                    .iter()
                    .filter(|(p, _)| ((p * 10.0) as usize).min(9) == b);
                let (sum, count) = bin.fold((0.0, 0usize), |(s, k), (p, r)| {
                    (s + p - f64::from(u8::from(*r)), k + 1)
                });
                if count == 0 { 0.0 } else { sum.abs() / n }
            })
            .sum();
        ms.sort_by(f64::total_cmp);
        println!("\n{file}: {} cases, {failed} failed", cases.len());
        for (k, s) in &shares {
            println!(
                "  accuracy {k}: {:.1} % ({}/{})",
                100.0 * s.right as f64 / s.of as f64,
                s.right,
                s.of
            );
        }
        println!("  Brier {:.3}, ECE {:.3}", brier / n, ece);
        if let (Some(p50), Some(p95)) = (ms.get(ms.len() / 2), ms.get(ms.len() * 95 / 100)) {
            println!("  ms per question: p50 {p50:.0}, p95 {p95:.0} ({threads} threads)");
        }
        if !reference.is_empty() {
            println!(
                "  against the reference: {compared} compared, largest difference {largest:.2e}, {other_top} other top options"
            );
        }
    }
    if let Some(path) = answers {
        std::fs::write(&path, written).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}

/// The first of the largest.
fn top(p: &[f64]) -> usize {
    (1..p.len()).fold(0, |best, i| if p[i] > p[best] { i } else { best })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_line(n: usize, line: &str) -> Result<HashMap<String, Value>, String> {
        let path = std::env::temp_dir().join(format!(
            "cdcs-reproduce-ref-{}-{n}.jsonl",
            std::process::id()
        ));
        std::fs::write(&path, line).unwrap();
        let result = load_reference(path.to_str().unwrap());
        let _ = std::fs::remove_file(&path);
        result
    }

    #[test]
    fn reference_without_probs_object_is_rejected() {
        for (n, line) in [
            r#"{"id":"a","probabilities":[{"option":"yes","probability":0.9}]}"#,
            r#"{"id":"b","probs":null}"#,
            r#"{"id":"c","probs":[0.5,0.5]}"#,
        ]
        .into_iter()
        .enumerate()
        {
            let e = load_line(n, line).unwrap_err();
            assert!(e.contains("probs"), "{line}: {e}");
        }
        let ok = load_line(3, r#"{"id":"ok","probs":{"yes":0.9,"no":0.1}}"#).unwrap();
        assert_eq!(ok["ok"]["yes"], 0.9);
    }
}
