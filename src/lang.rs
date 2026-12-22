//! Programın iki dili: Türkçe ve İngilizce. Her yazı yerinde, iki dilde birden yazılır.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    /// As Windows speaks: Turkish on a Turkish system, else English.
    #[default]
    Oto,
    Tr,
    En,
}

/// Whether texts are shown in English right now.
pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// The text in the chosen language.
pub fn t<'a>(turkish: &'a str, english: &'a str) -> &'a str {
    if en() { english } else { turkish }
}

/// `format!` in the chosen language: the Turkish pattern, the English one, then what both use.
/// Names in the patterns may also be taken from the surroundings.
#[macro_export]
macro_rules! tf {
    ($tr:literal, $en:literal $(, $($arg:tt)*)?) => {
        if $crate::lang::en() { format!($en $(, $($arg)*)?) } else { format!($tr $(, $($arg)*)?) }
    };
}

pub fn choose(l: Lang) {
    if cfg!(test) {
        return; // tests compare Turkish texts, whatever system they run on
    }
    let english = match l {
        Lang::Tr => false,
        Lang::En => true,
        Lang::Oto => !crate::window::speaks_turkish(),
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_take_the_same_values() {
        let n = 3;
        // Tests speak Turkish; the other branch is checked by the compiler.
        assert_eq!(tf!("{n} eşya, {}", "{n} items, {}", 5), "3 eşya, 5");
        assert_eq!(super::t("evet", "yes"), "evet");
    }
}
