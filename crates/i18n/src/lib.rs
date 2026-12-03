//! Shared localization for remotouch's two apps (from baucord's).
//!
//! FTL sources are embedded at compile time (one binary, no loose
//! files). The API is a process-global localizer plus the [`t!`]
//! macro:
//!
//! ```no_run
//! use i18n::t;
//! i18n::init(None); // None = follow the OS locale
//! let label = t!("connect");
//! let warn = t!("device-warning", "devices" => "mic \"USB\"");
//! ```
//!
//! Lookup falls back per-message to English, then to the message id
//! itself (so a missing translation is visible, never a crash).

use std::sync::RwLock;

use fluent_bundle::concurrent::FluentBundle;
/// Re-export used by the `t!` macro expansion.
pub use fluent_bundle::FluentArgs as Args;
use fluent_bundle::{FluentArgs, FluentResource};
use unic_langid::LanguageIdentifier;

type Bundle = FluentBundle<FluentResource>;

/// A shippable locale.
pub struct Locale {
    /// BCP-47 code.
    pub code: &'static str,
    /// The language's name in itself.
    pub native_name: &'static str,
    ftl: &'static str,
}

/// Every embedded locale. The first ("en") is the reference and the
/// fallback: it defines every message id.
pub const LOCALES: &[Locale] = &[
    Locale {
        code: "en",
        native_name: "English",
        ftl: include_str!("../locales/en.ftl"),
    },
    Locale {
        code: "es-AR",
        native_name: "Español (Argentina)",
        ftl: include_str!("../locales/es-AR.ftl"),
    },
    Locale {
        code: "pt-BR",
        native_name: "Português (Brasil)",
        ftl: include_str!("../locales/pt-BR.ftl"),
    },
];

struct State {
    current: Bundle,
    /// `None` when the current locale *is* English.
    fallback: Option<Bundle>,
}

static STATE: RwLock<Option<State>> = RwLock::new(None);

/// Initialize with a preferred BCP-47 code, or `None` to follow the OS
/// locale. Returns the resolved locale code. Call before building UI.
#[must_use]
pub fn init(preferred: Option<&str>) -> &'static str {
    set_locale(preferred)
}

/// Switch locale at runtime. Already-constructed widgets keep their
/// labels — frontends re-set or rebuild per their own strategy.
///
/// # Panics
/// If the locale lock is poisoned, i.e. a translation panicked
/// while holding it — the bundles are read-only after construction,
/// so that cannot happen in practice.
pub fn set_locale(preferred: Option<&str>) -> &'static str {
    let requested = preferred.map(str::to_owned).or_else(sys_locale::get_locale);
    let locale = resolve(requested.as_deref());
    let fallback = (locale.code != "en").then(|| build_bundle(&LOCALES[0]));
    let state = State {
        current: build_bundle(locale),
        fallback,
    };
    *STATE.write().expect("the locale lock") = Some(state);
    log::info!("i18n: locale set to {}", locale.code);
    locale.code
}

/// Translate a message id. Prefer the [`t!`] macro.
///
/// # Panics
/// If the locale lock is poisoned (see [`set_locale`]).
pub fn translate(id: &str, args: Option<&FluentArgs>) -> String {
    let guard = STATE.read().expect("the locale lock");
    let Some(state) = guard.as_ref() else {
        return id.to_string();
    };
    lookup(&state.current, id, args)
        .or_else(|| state.fallback.as_ref().and_then(|b| lookup(b, id, args)))
        .unwrap_or_else(|| {
            log::warn!("i18n: missing message `{id}`");
            id.to_string()
        })
}

fn lookup(bundle: &Bundle, id: &str, args: Option<&FluentArgs>) -> Option<String> {
    let message = bundle.get_message(id)?;
    let pattern = message.value()?;
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, args, &mut errors);
    for err in &errors {
        log::warn!("i18n: format error in `{id}`: {err}");
    }
    Some(text.into_owned())
}

fn build_bundle(locale: &Locale) -> Bundle {
    let langid: LanguageIdentifier = locale
        .code
        .parse()
        .unwrap_or_else(|_| LanguageIdentifier::default());
    let mut bundle = Bundle::new_concurrent(vec![langid]);
    // Fluent wraps placeables in Unicode bidi isolation marks by
    // default; they show as boxes in fonts without them, so keep them
    // off.
    bundle.set_use_isolating(false);
    match FluentResource::try_new(locale.ftl.to_owned()) {
        Ok(resource) => {
            if let Err(errors) = bundle.add_resource(resource) {
                for err in &errors {
                    log::error!("i18n: duplicate message in {}: {err}", locale.code);
                }
            }
        }
        Err((resource, errors)) => {
            for err in &errors {
                log::error!("i18n: parse error in {}: {err}", locale.code);
            }
            bundle.add_resource_overriding(resource);
        }
    }
    bundle
}

/// Best match for a requested code: exact, then language subtag, then
/// English.
fn resolve(requested: Option<&str>) -> &'static Locale {
    let Some(requested) = requested else {
        return &LOCALES[0];
    };
    if let Some(exact) = LOCALES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(requested))
    {
        return exact;
    }
    let lang = requested.split(['-', '_']).next().unwrap_or(requested);
    LOCALES
        .iter()
        .find(|l| {
            l.code
                .split('-')
                .next()
                .is_some_and(|c| c.eq_ignore_ascii_case(lang))
        })
        .unwrap_or(&LOCALES[0])
}

/// "just now", "5 minutes ago", "yesterday"…, for something `secs`
/// seconds ago, in the current language.
#[must_use]
pub fn ago(secs: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let count = |n: u64| {
        let mut args = FluentArgs::new();
        args.set("n", n);
        args
    };
    match secs {
        s if s < MINUTE => translate("time-just-now", None),
        s if s < HOUR => translate("time-minutes", Some(&count(s / MINUTE))),
        s if s < DAY => translate("time-hours", Some(&count(s / HOUR))),
        s => translate("time-days", Some(&count(s / DAY))),
    }
}

/// Translate a message: `t!("id")` or
/// `t!("id", "key" => value, ...)`.
#[macro_export]
macro_rules! t {
    ($id:expr) => {
        $crate::translate($id, None)
    };
    ($id:expr, $($key:literal => $value:expr),+ $(,)?) => {{
        let mut args = $crate::Args::new();
        $( args.set($key, $value); )+
        $crate::translate($id, Some(&args))
    }};
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use fluent_bundle::FluentResource;
    use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};

    use super::LOCALES;

    /// Each message id with the variables its value uses, sorted.
    fn catalog(code: &str, ftl: &'static str) -> BTreeMap<String, Vec<String>> {
        let resource = FluentResource::try_new(ftl.to_string())
            .unwrap_or_else(|(_, errors)| panic!("{code}.ftl does not parse: {errors:?}"));
        let mut messages = BTreeMap::new();
        for entry in resource.entries() {
            if let Entry::Message(message) = entry {
                let mut vars = Vec::new();
                if let Some(value) = &message.value {
                    variables(value, &mut vars);
                }
                vars.sort();
                vars.dedup();
                messages.insert(message.id.name.to_string(), vars);
            }
        }
        messages
    }

    fn variables(pattern: &Pattern<&str>, out: &mut Vec<String>) {
        for element in &pattern.elements {
            if let PatternElement::Placeable { expression } = element {
                expression_variables(expression, out);
            }
        }
    }

    fn expression_variables(expression: &Expression<&str>, out: &mut Vec<String>) {
        match expression {
            Expression::Inline(inline) => inline_variables(inline, out),
            Expression::Select { selector, variants } => {
                inline_variables(selector, out);
                for variant in variants {
                    variables(&variant.value, out);
                }
            }
        }
    }

    fn inline_variables(inline: &InlineExpression<&str>, out: &mut Vec<String>) {
        match inline {
            InlineExpression::VariableReference { id } => out.push(id.name.to_string()),
            InlineExpression::Placeable { expression } => expression_variables(expression, out),
            _ => {}
        }
    }

    #[test]
    fn every_locale_has_every_message_with_the_same_variables() {
        let reference = catalog(LOCALES[0].code, LOCALES[0].ftl);
        for locale in &LOCALES[1..] {
            let other = catalog(locale.code, locale.ftl);
            let missing: Vec<_> = reference
                .keys()
                .filter(|id| !other.contains_key(*id))
                .collect();
            let extra: Vec<_> = other
                .keys()
                .filter(|id| !reference.contains_key(*id))
                .collect();
            let mismatched: Vec<_> = reference
                .iter()
                .filter(|(id, vars)| other.get(*id).is_some_and(|theirs| theirs != *vars))
                .map(|(id, _)| id)
                .collect();
            assert!(
                missing.is_empty() && extra.is_empty() && mismatched.is_empty(),
                "{}: missing {missing:?}, not in en {extra:?}, other variables in {mismatched:?}",
                locale.code
            );
        }
    }
}
