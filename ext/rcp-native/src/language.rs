use nsh_core::i18n::Translations;
use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};

static ENGLISH: AtomicBool = AtomicBool::new(false);

// Native workers run outside the NSH surface, so they use the same bundled
// catalog with the language selected by the app.
static TRANSLATIONS: LazyLock<Translations> = LazyLock::new(|| {
    Translations::from_map(
        [
            ("zh", include_str!("../../../locales/zh.json")),
            ("en", include_str!("../../../locales/en.json")),
        ]
        .into_iter()
        .map(|(language, data)| {
            (
                language.to_owned(),
                serde_json::from_str(data).expect("invalid translation catalog"),
            )
        })
        .collect(),
    )
});

pub fn select(language: &str) {
    ENGLISH.store(language == "en", Ordering::Relaxed);
}

pub fn message(key: &str, args: &[(&str, String)]) -> String {
    TRANSLATIONS.translate(
        if ENGLISH.load(Ordering::Relaxed) {
            "en"
        } else {
            "zh"
        },
        key,
        args,
    )
}

macro_rules! tr {
    ($key:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::language::message($key, &[$((stringify!($name), ($value).to_string())),*])
    };
}

pub(crate) use tr;
