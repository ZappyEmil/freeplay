//! Norwegian and English, written side by side where they are used.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    /// Follow Windows.
    #[default]
    Auto,
    No,
    En,
}

static NOW: AtomicU8 = AtomicU8::new(0);

pub fn set(l: Lang) {
    let no = match l {
        Lang::No => true,
        Lang::En => false,
        // Primary language: 0x14 is Norwegian (Bokmål and Nynorsk).
        Lang::Auto => (unsafe { GetUserDefaultUILanguage() } & 0x3FF) == 0x14,
    };
    NOW.store(no as u8, Relaxed);
}

pub fn norwegian() -> bool {
    NOW.load(Relaxed) == 1
}

/// Picks the text for the current language.
pub fn t<T>(no: T, en: T) -> T {
    if norwegian() { no } else { en }
}

/// `tf!("{} av {}", "{} of {}", a, b)`: the same arguments in both languages.
#[macro_export]
macro_rules! tf {
    ($no:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::norwegian() { format!($no $(, $a)*) } else { format!($en $(, $a)*) }
    };
}
