use crate::matching::CatalogItem;
use crate::paths;
use serde::Deserialize;
use std::fs;
use std::path::Path;

pub const CLOUD_JSON: &str = include_str!("../catalogs/cloud.json");
pub const RICOH_JSON: &str = include_str!("../catalogs/ricoh.json");
pub const FUJI_JSON: &str = include_str!("../catalogs/fuji.json");
pub const SHARP_JSON: &str = include_str!("../catalogs/sharp.json");
pub const FUJI_OLD_JSON: &str = include_str!("../catalogs/fuji-old.json");

#[derive(Debug, Clone, Deserialize)]
pub struct CloudDriver {
    pub id: String,
    pub title: String,
    pub brand: String,
    #[serde(default)]
    pub name_prefix: String,
    #[serde(default)]
    pub version: String,
    pub driver_name: String,
    #[serde(default)]
    pub driver_name_alt: String,
    pub inf: String,
    pub zip_name: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub models: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CloudFile {
    drivers: Vec<CloudDriver>,
}

#[derive(Debug, Deserialize)]
struct BrandFile {
    #[serde(default)]
    drivers: Vec<CatalogItem>,
}

fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn read_catalog(name: &str, embedded: &str) -> String {
    let local = paths::data_dir().join("drivers/catalogs").join(name);
    if local.is_file() {
        fs::read_to_string(local).unwrap_or_else(|_| embedded.to_string())
    } else {
        embedded.to_string()
    }
}

pub fn load_cloud() -> Result<Vec<CloudDriver>, String> {
    let text = read_catalog("cloud.json", CLOUD_JSON);
    let parsed: CloudFile = serde_json::from_str(strip_bom(&text)).map_err(|e| e.to_string())?;
    Ok(parsed.drivers)
}

pub fn load_brand(brand: &str) -> Result<Vec<CatalogItem>, String> {
    let (name, embedded) = match brand {
        "Ricoh" => ("ricoh.json", RICOH_JSON),
        "FUJIFILM" => ("fuji.json", FUJI_JSON),
        "Sharp" => ("sharp.json", SHARP_JSON),
        "舊版 FUJI" => ("fuji-old.json", FUJI_OLD_JSON),
        _ => return Ok(Vec::new()),
    };
    let text = read_catalog(name, embedded);
    let parsed: BrandFile = serde_json::from_str(strip_bom(&text)).map_err(|e| e.to_string())?;
    Ok(parsed.drivers)
}

pub fn find_cloud_by_brand<'a>(drivers: &'a [CloudDriver], brand: &str) -> Option<&'a CloudDriver> {
    drivers.iter().find(|d| {
        d.brand == brand
            || (brand.eq_ignore_ascii_case("FUJIFILM") && d.brand.to_ascii_uppercase().contains("FUJI"))
            || (brand.to_ascii_uppercase().starts_with("KONICA") && d.brand.to_ascii_uppercase().contains("KONICA"))
    })
}

pub fn find_cloud_by_id<'a>(drivers: &'a [CloudDriver], id: &str) -> Option<&'a CloudDriver> {
    drivers.iter().find(|d| d.id == id)
}

pub fn cloud_matches_model(driver: &CloudDriver, model: &str) -> bool {
    for pat in &driver.models {
        if let Ok(re) = regex::Regex::new(pat) {
            if re.is_match(model) {
                return true;
            }
        }
    }
    false
}

pub fn write_embedded_catalogs(dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for (name, text) in [
        ("cloud.json", CLOUD_JSON),
        ("ricoh.json", RICOH_JSON),
        ("fuji.json", FUJI_JSON),
        ("sharp.json", SHARP_JSON),
        ("fuji-old.json", FUJI_OLD_JSON),
    ] {
        fs::write(dest.join(name), text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
