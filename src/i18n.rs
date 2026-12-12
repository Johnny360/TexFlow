//! Interface language. English is the main language; Portuguese is chosen automatically on
//! Portuguese systems and can be picked by hand (welcome screen and View menu).
//!
//! Texts are written in both languages right where they are used:
//! `tr!("Open", "Abrir")` or, with formatting, `tr!("{n} layers", "{n} camadas")` /
//! `tr!("{} New", "{} Novo", icon::PLUS)`.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    English,
    Portuguese,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::English, Lang::Portuguese];

    /// The name of the language in itself.
    pub fn name(self) -> &'static str {
        match self {
            Lang::English => "English",
            Lang::Portuguese => "Português",
        }
    }

    /// The system language when it is one TexFlow speaks, else English.
    pub fn system() -> Lang {
        match sys_locale::get_locale() {
            Some(l) if l.to_lowercase().starts_with("pt") => Lang::Portuguese,
            _ => Lang::English,
        }
    }
}

static PT: AtomicBool = AtomicBool::new(false);

/// Sets the language of the whole interface.
pub fn set(lang: Lang) {
    PT.store(lang == Lang::Portuguese, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if pt() { Lang::Portuguese } else { Lang::English }
}

/// True when the interface is in Portuguese.
#[inline]
pub fn pt() -> bool {
    PT.load(Ordering::Relaxed)
}

/// A text in English and in Portuguese. With only two literals it is a `&'static str`;
/// with format arguments (or `{name}` captures plus a trailing `;`) it is a `String`.
///
/// ```ignore
/// tr!("Open", "Abrir")                       // &'static str
/// tr!("{} New", "{} Novo", icon::PLUS)       // String
/// tr!("{n} layers", "{n} camadas";)          // String (inline captures)
/// ```
macro_rules! tr {
    ($en:literal, $pt:literal $(,)?) => {
        if $crate::i18n::pt() { $pt } else { $en }
    };
    ($en:literal, $pt:literal ;) => {
        if $crate::i18n::pt() { format!($pt) } else { format!($en) }
    };
    ($en:literal, $pt:literal, $($arg:expr),+ $(,)?) => {
        if $crate::i18n::pt() { format!($pt, $($arg),+) } else { format!($en, $($arg),+) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages() {
        let n = 3;
        set(Lang::English);
        assert_eq!(tr!("Open", "Abrir"), "Open");
        assert_eq!(tr!("{n} layers", "{n} camadas";), "3 layers");
        assert_eq!(tr!("{} x", "{} y", 1), "1 x");
        set(Lang::Portuguese);
        assert_eq!(tr!("Open", "Abrir"), "Abrir");
        assert_eq!(tr!("{n} layers", "{n} camadas";), "3 camadas");
        set(Lang::English);
    }
}
