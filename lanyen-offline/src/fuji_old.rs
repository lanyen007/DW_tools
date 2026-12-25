//! Legacy FUJI model matching, ported from fuji-old-lib.ps1.

use regex::Regex;

const RAW_BASE: &str = "https://raw.githubusercontent.com/lanyen007/FLGPQT/main/drivers/packages/fuji-old/";

#[derive(Clone)]
struct Pkg {
    gen: &'static str,
    families: &'static [&'static str],
    models: &'static [&'static str],
    family_models_apeos: Option<&'static [&'static str]>,
    family_models_docu: Option<&'static [&'static str]>,
    has_t2: bool,
    win10_only: bool,
    style: &'static str,
    x64: Option<&'static str>,
    x86: Option<&'static str>,
    win10x64: Option<&'static str>,
}

fn table() -> Vec<Pkg> {
    vec![
        Pkg { gen: "IV", families: &["DocuCentre"], models: &["C2263", "C2265"], family_models_apeos: None, family_models_docu: None, has_t2: false, win10_only: false, style: "fx", x64: Some("IV2265_64bit.exe"), x86: Some("IV2265_windows7_32bit.exe"), win10x64: None },
        Pkg { gen: "V", families: &["DocuCentre"], models: &["C2263", "C2265"], family_models_apeos: None, family_models_docu: None, has_t2: false, win10_only: false, style: "fx", x64: Some("DC_2263_2265_64bit.exe"), x86: Some("DC_2263_2265_32bit.exe"), win10x64: None },
        Pkg { gen: "IV", families: &["ApeosPort", "DocuCentre"], models: &["3070", "4070", "5070"], family_models_apeos: Some(&["3070", "4070", "5070"]), family_models_docu: Some(&["4070", "5070"]), has_t2: false, win10_only: false, style: "fx", x64: Some("IV5070_64bit.exe"), x86: Some("IV5070_32bit.exe"), win10x64: None },
        Pkg { gen: "IV", families: &["ApeosPort", "DocuCentre"], models: &["C2270", "C3370", "C3371", "C4470", "C5570"], family_models_apeos: None, family_models_docu: None, has_t2: false, win10_only: false, style: "fx", x64: Some("DocuCentre-IV_C5570.exe"), x86: None, win10x64: Some("DocuCentre-IV_C5570_win10_64bit.exe") },
        Pkg { gen: "VI", families: &["ApeosPort", "DocuCentre"], models: &["C2271", "C3370", "C3371", "C4471", "C5571", "C6671", "C7771"], family_models_apeos: None, family_models_docu: None, has_t2: false, win10_only: true, style: "vi", x64: None, x86: None, win10x64: Some("DocuCentre-VI_C5571_win10_64bit.exe") },
        Pkg { gen: "IV", families: &["ApeosPort", "DocuCentre"], models: &["C2275", "C3373", "C3375", "C4475", "C5575"], family_models_apeos: None, family_models_docu: None, has_t2: false, win10_only: false, style: "fx", x64: Some("AP-IV3375_5575_64bit.exe"), x86: Some("AP-IV3375_5575_32bit.exe"), win10x64: None },
        Pkg { gen: "V", families: &["ApeosPort", "DocuCentre"], models: &["C2275", "C3373", "C3375", "C4475", "C5575", "C6675", "C7775"], family_models_apeos: None, family_models_docu: None, has_t2: true, win10_only: false, style: "fx", x64: Some("ApeosPort_V_3375_5575_64bit.exe"), x86: Some("ApeosPort_V_3375_5575_32bit.exe"), win10x64: None },
        Pkg { gen: "V", families: &["ApeosPort", "DocuCentre"], models: &["C2276", "C3374", "C3376", "C4476", "C5576", "C6676", "C7776"], family_models_apeos: None, family_models_docu: None, has_t2: false, win10_only: false, style: "k533", x64: Some("ffap5c7776pcl6240110w646izc.exe"), x86: Some("ffap5c7776pcl6240110w643izc.exe"), win10x64: None },
    ]
}

struct Ident {
    family: Option<String>,
    gen: String,
    prefix: String,
    num: String,
    t2: bool,
}

fn identity(text: &str) -> Option<Ident> {
    let mut s = Regex::new(r"\s+").unwrap().replace_all(text.trim(), " ").into_owned();
    s = Regex::new(r"(?i)\s+Multifunction\b.*$").unwrap().replace(&s, "").into_owned();
    s = Regex::new(r"(?i)\s+v\s+\d[\d\.\s]*$").unwrap().replace(&s, "").into_owned();
    let family = if Regex::new(r"(?i)DocuCentre").unwrap().is_match(&s) {
        Some("DocuCentre".into())
    } else if Regex::new(r"(?i)Apeos\s*Port").unwrap().is_match(&s) {
        Some("ApeosPort".into())
    } else if Regex::new(r"(?i)\bApeos\b").unwrap().is_match(&s) {
        Some("Apeos".into())
    } else {
        None
    };
    let m = Regex::new(r"(?i)(?:DocuCentre|Apeos\s*Port|Apeos)\s*-\s*(VII|VI|IV|V)\b").unwrap().captures(&s);
    let (gen, gen_at) = if let Some(c) = m {
        let g = c.get(1).unwrap();
        (g.as_str().to_ascii_uppercase(), g.end())
    } else if let Some(c) = Regex::new(r"(?i)(?:^|[^A-Za-z])(VII|VI|IV|V)\s+(?:C\s*)?\d{4}\b").unwrap().captures(&s) {
        let g = c.get(1).unwrap();
        (g.as_str().to_ascii_uppercase(), g.end())
    } else {
        return None;
    };
    let tail = &s[gen_at.min(s.len())..];
    let nm = Regex::new(r"(?i)^\s*((?:C\s*)?)(\d{4})\b").unwrap().captures(tail)?;
    let prefix = if nm.get(1).unwrap().as_str().to_ascii_uppercase().contains('C') {
        "C".into()
    } else {
        String::new()
    };
    let num = nm.get(2).unwrap().as_str().to_string();
    let after = &tail[nm.get(0).unwrap().end()..];
    let t2 = Regex::new(r"(?i)^\s+T2?\b").unwrap().is_match(after);
    Some(Ident { family, gen, prefix, num, t2 })
}

fn filename(pkg: &Pkg, is64: bool, win10: bool) -> Option<&'static str> {
    if pkg.win10_only {
        if is64 && win10 {
            return pkg.win10x64;
        }
        return None;
    }
    if is64 && win10 {
        if let Some(f) = pkg.win10x64 {
            return Some(f);
        }
    }
    if is64 {
        return pkg.x64;
    }
    pkg.x86
}

fn family_for(pkg: &Pkg, wanted: Option<&str>, token: &str) -> Option<String> {
    if pkg.family_models_apeos.is_some() || pkg.family_models_docu.is_some() {
        if let Some(w) = wanted {
            let list = if w == "ApeosPort" { pkg.family_models_apeos } else if w == "DocuCentre" { pkg.family_models_docu } else { None };
            if list.map(|l| l.contains(&token)).unwrap_or(false) {
                return Some(w.to_string());
            }
            return None;
        }
        for name in ["DocuCentre", "ApeosPort"] {
            let list = if name == "ApeosPort" { pkg.family_models_apeos } else { pkg.family_models_docu };
            if list.map(|l| l.contains(&token)).unwrap_or(false) {
                return Some(name.into());
            }
        }
        return None;
    }
    if let Some(w) = wanted {
        if pkg.families.contains(&w) {
            return Some(w.to_string());
        }
        return None;
    }
    if pkg.families.contains(&"DocuCentre") {
        return Some("DocuCentre".into());
    }
    Some(pkg.families[0].to_string())
}

pub struct FujiOldHit {
    pub filename: String,
    pub url: String,
    pub driver_name: String,
    pub model: String,
}

fn resolve(id: &Ident, is64: bool, win10: bool, want_t2: bool) -> Option<(Pkg, String, String, bool)> {
    for pkg in table() {
        if pkg.gen != id.gen {
            continue;
        }
        if want_t2 && !pkg.has_t2 {
            continue;
        }
        let exact = format!("{}{}", id.prefix, id.num);
        let token = if pkg.models.contains(&exact.as_str()) {
            exact
        } else if id.prefix.is_empty() {
            let c = format!("C{}", id.num);
            if pkg.models.contains(&c.as_str()) {
                c
            } else {
                continue;
            }
        } else {
            continue;
        };
        let fam = family_for(&pkg, id.family.as_deref(), &token)?;
        let file = filename(&pkg, is64, win10)?;
        return Some((pkg, fam, token, want_t2 && file_has_t2_pkg(&id.gen)));
    }
    None
}

fn file_has_t2_pkg(gen: &str) -> bool {
    gen == "V"
}

pub fn find_fuji_old(model: &str, is64: bool, win10: bool) -> Option<FujiOldHit> {
    if let Some(c) = Regex::new(r"(?i)DocuPrint\s+(2065|3055)\b").unwrap().captures(model) {
        let token = c.get(1).unwrap().as_str();
        let file = if is64 { "ffdp3055pcl623121nw646izc.exe" } else { "ffdp3055pcl623121nw643izc.exe" };
        let driver = format!("FF K573p for DocuPrint {token} PCL 6");
        return Some(FujiOldHit {
            filename: file.into(),
            url: format!("{RAW_BASE}{file}"),
            driver_name: driver.clone(),
            model: format!("DocuPrint {token}"),
        });
    }
    let id = identity(model)?;
    let hit = if id.t2 {
        resolve(&id, is64, win10, true).or_else(|| resolve(&id, is64, win10, false))
    } else {
        resolve(&id, is64, win10, false)
    }?;
    let (pkg, fam, token, use_t2) = hit;
    let shown = if use_t2 { format!("{token} T2") } else { token.clone() };
    let driver = match pkg.style {
        "vi" => format!("FF K529p for {fam}-{} {token} PCL 6", pkg.gen),
        "k533" => format!("FF K533p for {fam}-{} {shown} PCL 6", pkg.gen),
        _ => format!("FX {fam}-{} {shown} PCL 6", pkg.gen),
    };
    let file = filename(&pkg, is64, win10)?;
    Some(FujiOldHit {
        filename: file.into(),
        url: format!("{RAW_BASE}{file}"),
        driver_name: driver,
        model: format!("{fam}-{} {shown}", pkg.gen),
    })
}

pub fn all_fuji_old_files() -> Vec<(&'static str, String)> {
    let mut files = vec![
        "AP-IV3375_5575_32bit.exe",
        "AP-IV3375_5575_64bit.exe",
        "ApeosPort_V_3375_5575_32bit.exe",
        "ApeosPort_V_3375_5575_64bit.exe",
        "DC_2263_2265_32bit.exe",
        "DC_2263_2265_64bit.exe",
        "DocuCentre-IV_C5570.exe",
        "DocuCentre-IV_C5570_win10_64bit.exe",
        "DocuCentre-VI_C5571_win10_64bit.exe",
        "IV2265_64bit.exe",
        "IV2265_windows7_32bit.exe",
        "IV5070_32bit.exe",
        "IV5070_64bit.exe",
        "ffap5c7776pcl6240110w643izc.exe",
        "ffap5c7776pcl6240110w646izc.exe",
        "ffdp3055pcl623121nw643izc.exe",
        "ffdp3055pcl623121nw646izc.exe",
    ];
    files.sort();
    files.dedup();
    files
        .into_iter()
        .map(|f| (f, format!("{RAW_BASE}{f}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apeosport_v_3375() {
        let hit = find_fuji_old("FUJIFILM ApeosPort-V 3375", true, true).expect("hit");
        assert_eq!(hit.filename, "ApeosPort_V_3375_5575_64bit.exe");
        assert!(hit.driver_name.contains("ApeosPort-V"));
    }

    #[test]
    fn newer_apeos_not_legacy() {
        assert!(find_fuji_old("Apeos C3570", true, true).is_none());
    }

    #[test]
    fn docuprint_3055() {
        let hit = find_fuji_old("DocuPrint 3055", true, true).unwrap();
        assert!(hit.filename.contains("646"));
    }
}
