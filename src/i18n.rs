use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
}

impl Language {
    pub const ALL: &'static [Language] = &[Language::English];
}

impl From<Language> for &'static str {
    fn from(language: Language) -> Self {
        match language {
            Language::English => "en",
        }
    }
}

impl FromStr for Language {
    type Err = ();

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        match code {
            "en" => Ok(Language::English),
            _ => Err(()),
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Language::English => "English",
        }
        .fmt(f)
    }
}

pub fn set_language(language: Language) {
    rust_i18n::set_locale(language.into());
}
