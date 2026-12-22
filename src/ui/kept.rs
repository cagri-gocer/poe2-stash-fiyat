//! Sayfaların kendi sakladıkları: notlar, favoriler, kayıtlı aramalar (cache/sayfa.json).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Convert {
    pub n: f64,
    pub a: String,
    pub b: String,
}

/// Marks on the search page. Keys are the kind and the search text: "waystone:tra f".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marks {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub no: BTreeMap<String, u8>,
    #[serde(default)]
    pub yes: BTreeMap<String, u8>,
    /// Least numbers, by kind and name.
    #[serde(default)]
    pub n: BTreeMap<String, f64>,
    /// All wanted ones have to be there, not just one.
    #[serde(default)]
    pub all: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub ad: String,
    pub metin: String,
    /// Folder it is shown in; empty for none.
    #[serde(default)]
    pub klasor: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModList {
    pub group: String,
    pub ilvl: u32,
    /// Second item kind to compare with; empty for none.
    #[serde(default)]
    pub other: String,
}

/// What counts as cheap and as valuable on the filter page, in exalted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub low: f64,
    pub high: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// Starred market entries as "category/name".
    pub stars: Vec<String>,
    pub convert: Convert,
    pub marks: Marks,
    pub searches: Vec<Saved>,
    pub mods: ModList,
    /// Areas whose lasting reward was taken.
    pub rewards: Vec<String>,
    pub note: String,
    pub limits: Limits,
}

impl Kept {
    fn of(all: &Map<String, Value>) -> Kept {
        // Each part is read on its own, so one damaged part cannot cost the others.
        fn part<T: DeserializeOwned>(all: &Map<String, Value>, name: &str, first: T) -> T {
            all.get(name).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or(first)
        }
        let marks = Marks { kind: "waystone".into(), no: BTreeMap::new(), yes: BTreeMap::new(), n: BTreeMap::new(), all: false };
        Kept {
            stars: part(all, "yildiz", vec![]),
            convert: part(all, "cevir", Convert { n: 1.0, a: "Divine Orb".into(), b: "Exalted Orb".into() }),
            marks: part(all, "regex", marks),
            searches: part(all, "aramalar", vec![]),
            mods: part(all, "modlar", ModList { group: "Rings".into(), ilvl: 82, other: String::new() }),
            rewards: part(all, "odul", vec![]),
            note: part(all, "not", String::new()),
            limits: part(all, "filtre", Limits { low: 0.2, high: 5.0 }),
        }
    }

    pub fn load(path: &Path) -> Kept {
        Kept::of(&read(path))
    }

    /// Writes the file through a second one, so a crash cannot leave half of it.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut all = read(path);
        let mut put = |k: &str, v: serde_json::Result<Value>| v.map(|v| all.insert(k.into(), v));
        put("yildiz", serde_json::to_value(&self.stars))?;
        put("cevir", serde_json::to_value(&self.convert))?;
        put("regex", serde_json::to_value(&self.marks))?;
        put("aramalar", serde_json::to_value(&self.searches))?;
        put("modlar", serde_json::to_value(&self.mods))?;
        put("odul", serde_json::to_value(&self.rewards))?;
        put("not", serde_json::to_value(&self.note))?;
        put("filtre", serde_json::to_value(&self.limits))?;
        let next: PathBuf = path.with_extension("yeni");
        std::fs::write(&next, serde_json::to_vec(&all)?)?;
        std::fs::rename(next, path)
    }
}

fn read(path: &Path) -> Map<String, Value> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_damaged_part() {
        let f = std::env::temp_dir().join(format!("stash-fiyat-sayfa-{}.json", std::process::id()));
        std::fs::write(&f, r#"{"not":"merhaba","regex":7,"eski":1,"modlar":{"group":"Belts","ilvl":70},"aramalar":[{"ad":"a","metin":"b"}],"yildiz":["Currency/Divine Orb"]}"#).unwrap();
        let mut k = Kept::load(&f);
        assert!(k.note == "merhaba" && k.marks.kind == "waystone" && k.stars.len() == 1);
        // Written before folders and the second kind existed.
        assert!(k.mods.group == "Belts" && k.mods.other.is_empty() && k.searches[0].klasor.is_empty());
        k.marks.no.insert("waystone:tra f".into(), 1);
        k.save(&f).unwrap();
        assert_eq!(Kept::load(&f), k);
        // The program itself looks up the marks, and what we do not know stays.
        let raw = read(&f);
        assert!(raw["regex"]["no"]["waystone:tra f"] == 1 && raw["eski"] == 1);
        std::fs::remove_file(f).unwrap();
    }
}
