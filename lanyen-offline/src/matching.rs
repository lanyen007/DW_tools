use crate::model_maps::{ModelDriver, ModelPackage, RICOH_DRIVERS, RICOH_PACKAGES, SHARP_DRIVERS, SHARP_PACKAGES};
use regex::Regex;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default, rename = "type")]
    pub dtype: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub host: String,
}

#[derive(Debug, Clone)]
pub struct ScoredItem {
    pub score: i32,
    pub item: CatalogItem,
}

pub fn brand_from_model(model: &str) -> Option<&'static str> {
    let t = model;
    let ricoh = Regex::new(r"(?i)RICOH|Gestetner|LANIER|SAVIN|Aficio|\bIM\s*C|\bMP\s*C|\bIMC").unwrap();
    let fuji = Regex::new(r"(?i)FUJIFILM|Fuji\s*Xerox|Xerox|Apeos|DocuCentre|DocuPrint|ApeosPort").unwrap();
    let sharp = Regex::new(r"(?i)SHARP|\bMX-|\bBP-|\bAR-").unwrap();
    let canon = Regex::new(r"(?i)Canon|imageRUNNER|iR-ADV|imageFORCE|imageCLASS|i-SENSYS|imagePRESS").unwrap();
    let konica = Regex::new(r"(?i)KONICA|MINOLTA|bizhub|Accurio|Develop|\bineo\b").unwrap();
    if ricoh.is_match(t) {
        return Some("Ricoh");
    }
    if fuji.is_match(t) {
        return Some("FUJIFILM");
    }
    if sharp.is_match(t) {
        return Some("Sharp");
    }
    if canon.is_match(t) {
        return Some("Canon");
    }
    if konica.is_match(t) {
        return Some("KONICA MINOLTA");
    }
    None
}

pub fn brand_supported(brand: &str) -> bool {
    matches!(
        brand,
        "Ricoh" | "Sharp" | "FUJIFILM" | "Canon" | "KONICA MINOLTA"
    )
}

pub fn normalize_model_key(text: &str) -> String {
    let mut s = text.to_ascii_uppercase();
    let re = Regex::new(r"(?i)\b(RICOH|FUJIFILM|FUJI\s*XEROX|XEROX|SHARP|CANON|KONICA\s*MINOLTA|KONICA|MINOLTA|AFICIO|GESTETNER|LANIER|SAVIN|DEVELOP)\b").unwrap();
    s = re.replace_all(&s, " ").into_owned();
    let re2 = Regex::new(r"[_/\\]+").unwrap();
    s = re2.replace_all(&s, " ").into_owned();
    let re3 = Regex::new(r"\s+").unwrap();
    re3.replace_all(s.trim(), " ").into_owned()
}

pub fn model_compact(text: &str) -> String {
    normalize_model_key(text).replace(['-', ' '], "")
}

pub fn match_score(query: &str, candidate: &str) -> i32 {
    let qn = normalize_model_key(query);
    let cn = normalize_model_key(candidate);
    if qn.is_empty() || cn.is_empty() {
        return 0;
    }
    let qc = model_compact(query);
    let cc = model_compact(candidate);
    if qn == cn || qc == cc {
        return 1000;
    }
    if cn.contains('/') {
        let parts: Vec<&str> = cn.split(|c| c == '/' || c == ' ').filter(|p| !p.is_empty()).collect();
        for p in parts {
            let pc = p.replace(['-', ' '], "");
            if !pc.is_empty() && (qc == pc || qc.contains(&pc) || pc.contains(&qc)) {
                if qc == pc {
                    return 950;
                }
                return 800;
            }
        }
        let prefix_re = Regex::new(r"(?i)\b(IM|MP|MX|BP|AR|Apeos(?:Port)?|DocuCentre|DocuPrint|bizhub|iR-?ADV|imageRUNNER)\b").unwrap();
        if let Some(m) = prefix_re.captures(&qn) {
            let prefix = m.get(1).unwrap().as_str().to_ascii_uppercase();
            let num_re = Regex::new(r"([A-Z]*\d{3,5}[A-Z]*)").unwrap();
            if let Some(nm) = num_re.captures(&qc) {
                let num = nm.get(1).unwrap().as_str();
                if cc.contains(num) && cn.contains(&prefix[..prefix.len().min(2)]) {
                    return 900;
                }
                if cc.contains(num) {
                    return 850;
                }
            }
        }
    }
    if !qc.is_empty() && !cc.is_empty() && (qc.contains(&cc) || cc.contains(&qc)) {
        let ratio = (qc.len().min(cc.len()) as f64) / (qc.len().max(cc.len()) as f64);
        return (700.0 + 200.0 * ratio) as i32;
    }
    let split = Regex::new(r"[\s\-]+").unwrap();
    let q_tokens: Vec<&str> = split.split(&qn).filter(|t| t.len() >= 2).collect();
    let c_tokens: Vec<&str> = split.split(&cn).filter(|t| t.len() >= 2).collect();
    if q_tokens.is_empty() || c_tokens.is_empty() {
        return 0;
    }
    let mut hit = 0;
    for t in &q_tokens {
        for u in &c_tokens {
            if t == u || t.contains(u) || u.contains(t) {
                hit += 1;
                break;
            }
        }
    }
    if hit == 0 {
        return 0;
    }
    (100.0 + 400.0 * hit as f64 / q_tokens.len().max(c_tokens.len()) as f64) as i32
}

fn os_pref(os: &str) -> i32 {
    let o = os.to_ascii_lowercase();
    if o.contains("win64") || o.contains("x64") || o.contains("64") {
        30
    } else if o == "windows" {
        20
    } else if o.contains("win32") || o.contains("x86") || o.contains("32") {
        5
    } else {
        10
    }
}

fn type_pref(t: &str) -> i32 {
    let u = t.to_ascii_uppercase();
    if u.contains("PCL6") {
        40
    } else if u.contains("PCL") {
        30
    } else if u.contains("UPD") || u.contains("UNIVERSAL") || u.contains("MMD") || u.contains("UD3") || u.contains("GENERIC") {
        25
    } else if u.contains("PS") {
        15
    } else if u.contains("DRIVER") {
        10
    } else if u.contains("TWAIN") || u.contains("SCAN") || u.contains("PC-FAX") || u.contains("MAC") || t.contains("教學") || t.contains("備用") {
        -50
    } else {
        0
    }
}

pub fn find_catalog_matches(drivers: &[CatalogItem], query: &str, top: usize) -> Vec<ScoredItem> {
    let skip_type = Regex::new(r"(?i)教學|備用|TWAIN|WIA|PC-FAX|Mac|Scan").unwrap();
    let mut scored = Vec::new();
    for d in drivers {
        if d.kind == "backup" || d.kind == "guide" {
            continue;
        }
        if skip_type.is_match(&d.dtype) {
            continue;
        }
        let base = match_score(query, &d.model);
        if base < 700 {
            continue;
        }
        let score = base + os_pref(&d.os) + type_pref(&d.dtype);
        scored.push(ScoredItem {
            score,
            item: d.clone(),
        });
    }
    scored.sort_by(|a, b| b.score.cmp(&a.score));
    scored.truncate(top);
    scored
}

fn is_alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

fn token_in_text(text: &str, token: &str) -> bool {
    if token.trim().is_empty() {
        return false;
    }
    let hay: Vec<char> = text.to_ascii_uppercase().chars().collect();
    let parts: Vec<Vec<char>> = token
        .to_ascii_uppercase()
        .split_whitespace()
        .map(|p| p.chars().collect())
        .collect();
    if parts.is_empty() || parts.iter().any(|p| p.is_empty()) {
        return false;
    }
    fn match_from(hay: &[char], parts: &[Vec<char>], start: usize) -> Option<usize> {
        let mut i = start;
        for (pi, part) in parts.iter().enumerate() {
            if pi > 0 {
                while i < hay.len() && hay[i].is_whitespace() {
                    i += 1;
                }
            }
            if i + part.len() > hay.len() || hay[i..i + part.len()] != part[..] {
                return None;
            }
            i += part.len();
        }
        Some(i)
    }
    for start in 0..hay.len() {
        if let Some(end) = match_from(&hay, &parts, start) {
            let before_ok = start == 0 || !is_alnum(hay[start - 1]);
            let after_ok = end == hay.len() || !is_alnum(hay[end]);
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

fn ricoh_token(name: &str) -> String {
    let mut t = name.to_ascii_uppercase();
    t = t.strip_prefix("RICOH ").unwrap_or(&t).to_string();
    t = t.strip_prefix("AFICIO ").unwrap_or(&t).to_string();
    let re = Regex::new(r"\s+PCL\s*6\s*$").unwrap();
    t = re.replace(&t, "").into_owned();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sharp_token(name: &str) -> String {
    let mut t = name.to_ascii_uppercase();
    t = t.strip_prefix("SHARP ").unwrap_or(&t).to_string();
    for suf in [r"\s+PCL\s*6\s*$", r"\s+SPDL2_T1\s*$", r"\s+T1\s*$"] {
        let re = Regex::new(suf).unwrap();
        t = re.replace(&t, "").into_owned();
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct ModelHit {
    pub driver_name: String,
    pub package_id: String,
    pub package: &'static ModelPackage,
}

fn find_model<'a>(
    text: &str,
    drivers: &'a [ModelDriver],
    packages: &'static [ModelPackage],
    token_fn: fn(&str) -> String,
) -> Option<ModelHit> {
    if text.trim().is_empty() {
        return None;
    }
    let upper = text.to_ascii_uppercase();
    let mut best: Option<&ModelDriver> = None;
    let mut best_len = -1i32;
    for d in drivers {
        let token = if d.match_token.is_empty() {
            token_fn(d.name)
        } else {
            d.match_token.to_string()
        };
        if !token_in_text(&upper, &token) {
            continue;
        }
        let len = token.replace(' ', "").len() as i32;
        if len > best_len {
            best = Some(d);
            best_len = len;
        }
    }
    let hit = best?;
    let pkg = packages.iter().find(|p| p.id == hit.package)?;
    Some(ModelHit {
        driver_name: hit.name.to_string(),
        package_id: hit.package.to_string(),
        package: pkg,
    })
}

pub fn find_ricoh_model(text: &str) -> Option<ModelHit> {
    find_model(text, RICOH_DRIVERS, RICOH_PACKAGES, ricoh_token)
}

pub fn find_sharp_model(text: &str) -> Option<ModelHit> {
    find_model(text, SHARP_DRIVERS, SHARP_PACKAGES, sharp_token)
}

pub fn printer_display_name(prefix: &str, model: &str, ip: &str) -> String {
    if model.trim().is_empty() {
        return format!("{prefix} {ip}");
    }
    let mut clean: String = model
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { ' ' } else { c })
        .collect();
    clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.len() > 40 {
        clean = clean.chars().take(40).collect::<String>().trim().to_string();
    }
    format!("{clean} ({ip})")
}

pub fn cloud_display_name(prefix: &str, model: &str, ip: &str) -> String {
    if model.trim().is_empty() {
        return format!("{prefix} {ip}");
    }
    let mut clean: String = model
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { ' ' } else { c })
        .collect();
    clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() > 60 {
        clean = clean.chars().take(60).collect::<String>().trim().to_string();
    }
    if clean.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
        format!("{clean} ({ip})")
    } else {
        format!("{prefix} {clean} ({ip})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ricoh_im_c3000_matches_model_driver() {
        let hit = find_ricoh_model("RICOH IM C3000").expect("match");
        assert_eq!(hit.driver_name, "RICOH IM C3000 PCL 6");
        assert_eq!(hit.package.file, "RICOH_PCL6_IM_C3000_C6000_3.4.0.0.zip");
    }

    #[test]
    fn ricoh_im_c300f_uses_c300_driver() {
        let hit = find_ricoh_model("IM C300F").expect("match");
        assert_eq!(hit.driver_name, "RICOH IM C300 PCL 6");
    }

    #[test]
    fn sharp_mx_m5070_matches() {
        let hit = find_sharp_model("SHARP MX-M5070").expect("match");
        assert!(hit.driver_name.contains("MX-M5070"));
    }

    #[test]
    fn catalog_score_exact() {
        assert_eq!(match_score("IM C3000", "IM C3000"), 1000);
        assert_eq!(match_score("IM C3000", "IM C3000"), 1000);
        assert!(match_score("MX-3071", "MX452") < 700);
        assert!(match_score("MX-3071", "MX452") < 700);
    }

    #[test]
    fn brand_detect() {
        assert_eq!(brand_from_model("RICOH MP C4504"), Some("Ricoh"));
        assert_eq!(brand_from_model("Apeos C3570"), Some("FUJIFILM"));
        assert_eq!(brand_from_model("SHARP MX-M266N"), Some("Sharp"));
    }
}
