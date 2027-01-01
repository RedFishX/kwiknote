//! Langue de l'interface : français si Windows est en français, anglais sinon.

use std::sync::OnceLock;

pub fn french() -> bool {
    static FRENCH: OnceLock<bool> = OnceLock::new();
    *FRENCH.get_or_init(crate::platform::in_french)
}

/// Le texte dans la langue de l'interface.
pub fn tr(english: &'static str, french: &'static str) -> &'static str {
    if self::french() { french } else { english }
}

/// Comme `tr`, avec des valeurs à insérer.
macro_rules! trf {
    ($english:literal, $french:literal $(, $value:expr)*) => {
        if $crate::lang::french() { format!($french $(, $value)*) } else { format!($english $(, $value)*) }
    };
}
pub(crate) use trf;

/// Nom d'un raccourci, avec les touches telles qu'écrites sur le clavier.
pub fn keys(name: &str) -> String {
    if french() { name.replace("Shift", "Maj").replace("Space", "Espace") } else { name.to_owned() }
}
