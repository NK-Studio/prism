//! Physical lengths in action steps. A step parameter `{"mm": 14.1}` becomes pixels at the
//! active document's resolution when the step runs, as CLIP STUDIO's millimetre settings do, so
//! one action fits documents of every resolution. `"whole": true` rounds to whole pixels and
//! `"min"` / `"max"` keep the result in the command's range.
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

/// Nesting searched in a step's parameters.
const MAX_DEPTH: usize = 16;

/// `v` as a length object: the millimetres and its options.
fn length(v: &Value) -> Option<&serde_json::Map<String, Value>> {
    v.as_object().filter(|o| o.contains_key("mm") && o.keys().all(|k| matches!(k.as_str(), "mm" | "whole" | "min" | "max")))
}

fn has_length(v: &Value, depth: usize) -> bool {
    if length(v).is_some() {
        return true;
    }
    depth < MAX_DEPTH
        && match v {
            Value::Object(o) => o.values().any(|v| has_length(v, depth + 1)),
            Value::Array(a) => a.iter().any(|v| has_length(v, depth + 1)),
            _ => false,
        }
}

fn convert(v: &mut Value, dpi: f64, depth: usize) -> std::result::Result<(), String> {
    if let Some(o) = length(v) {
        let number = |k: &str| match o.get(k) {
            None => Ok(None),
            Some(v) => v.as_f64().filter(|v| v.is_finite() && v.abs() <= 1e6).map(Some).ok_or_else(|| format!("a length's `{k}` must be a number")),
        };
        let mm = number("mm")?.ok_or("a length needs `mm`")?;
        let whole = match o.get("whole") {
            None => false,
            Some(v) => v.as_bool().ok_or("a length's `whole` must be a boolean")?,
        };
        let mut px = mm * dpi / 25.4;
        if let Some(min) = number("min")? {
            px = px.max(min);
        }
        if let Some(max) = number("max")? {
            px = px.min(max);
        }
        *v = if whole { json!(px.round() as i64) } else { json!((px * 1000.0).round() / 1000.0) };
        return Ok(());
    }
    if depth >= MAX_DEPTH {
        return Ok(());
    }
    match v {
        Value::Object(o) => o.values_mut().try_for_each(|v| convert(v, dpi, depth + 1)),
        Value::Array(a) => a.iter_mut().try_for_each(|v| convert(v, dpi, depth + 1)),
        _ => Ok(()),
    }
}

/// `params` with every length in the active document's pixels.
pub(crate) fn in_pixels(s: &Session, mut params: Value) -> Result<Value> {
    if !has_length(&params, 0) {
        return Ok(params);
    }
    let dpi = f64::from(s.active().ok_or(EngineError::NoDocument)?.doc.resolution_dpi);
    let dpi = if dpi.is_finite() && dpi > 0.0 { dpi } else { 72.0 };
    convert(&mut params, dpi, 0).map_err(|msg| EngineError::BadParams { cmd: "actions.play".into(), msg })?;
    Ok(params)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(dpi: u32) -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 40, "height": 40, "resolution": dpi})).unwrap();
        s
    }

    #[test]
    fn millimetres_follow_the_document_resolution() {
        let p = json!({"width": {"mm": 25.4}, "deep": [{"dx": {"mm": -1.41, "whole": true}}], "color": "#fff", "n": 3});
        assert_eq!(in_pixels(&session(72), p.clone()).unwrap(), json!({"width": 72.0, "deep": [{"dx": -4}], "color": "#fff", "n": 3}));
        assert_eq!(in_pixels(&session(600), p).unwrap()["deep"][0]["dx"], json!(-33));
        assert_eq!(in_pixels(&session(72), json!({"w": {"mm": 0.1, "min": 1}, "c": {"mm": 1000, "max": 200}})).unwrap(), json!({"w": 1.0, "c": 200.0}));
        // Other objects are left alone.
        let other = json!({"at": {"mm": 1, "unit": 2}, "n": 1.5});
        assert_eq!(in_pixels(&Session::new(), other.clone()).unwrap(), other);
    }

    #[test]
    fn bad_lengths_are_errors() {
        for v in [json!({"mm": "1"}), json!({"mm": 1e300}), json!({"mm": 1, "whole": 1}), json!({"mm": 1, "min": null})] {
            assert!(in_pixels(&session(72), json!({"width": v})).is_err());
        }
        assert!(in_pixels(&Session::new(), json!({"width": {"mm": 1}})).is_err(), "no document");
        // Too deep to search: untouched, no overflow.
        let mut deep = json!({"mm": 1});
        for _ in 0..100 {
            deep = json!([deep]);
        }
        assert_eq!(in_pixels(&session(72), deep.clone()).unwrap(), deep);
    }
}
