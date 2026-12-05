//! Source selection for one field in an installation settings section.

/// The effective field and its authority are decided together. Invalid values
/// are still present and owned by their selected source; the section validates
/// the result after overlaying all of its fields.
pub struct EffectiveSetting<T> {
    source: SettingSource,
    value: Option<T>,
    saved_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingSource {
    Environment(&'static str),
    Admin,
    Unset,
}

impl<T> std::fmt::Debug for EffectiveSetting<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EffectiveSetting")
            .field("source", &self.source())
            .finish_non_exhaustive()
    }
}

impl<T> EffectiveSetting<T> {
    pub fn resolve(name: &'static str, environment: Option<T>, base: Option<(T, i64)>) -> Self {
        let saved_at = base.as_ref().map(|(_, changed_at)| *changed_at);
        let (source, value) = match (environment, base) {
            (Some(value), _) => (SettingSource::Environment(name), Some(value)),
            (None, Some((value, _))) => (SettingSource::Admin, Some(value)),
            (None, None) => (SettingSource::Unset, None),
        };
        Self {
            source,
            value,
            saved_at,
        }
    }

    /// Redacted metadata; this never returns a credential or payload.
    pub fn source(&self) -> SettingSource {
        self.source
    }

    pub fn admin_writable(&self) -> bool {
        !matches!(self.source(), SettingSource::Environment(_))
    }

    /// Timestamp of the stored field, including a currently shadowed fallback.
    pub fn saved_at(&self) -> Option<i64> {
        self.saved_at
    }

    pub fn into_value(self) -> Option<T> {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::{EffectiveSetting, SettingSource};

    #[test]
    fn present_empty_is_environment_owned_before_validation() {
        let field = EffectiveSetting::resolve("SETTING", Some(""), Some(("saved", 17)));
        assert_eq!(field.source(), SettingSource::Environment("SETTING"));
        assert!(!field.admin_writable());
        assert_eq!(field.saved_at(), Some(17));
        assert_eq!(field.into_value(), Some(""));
    }

    #[test]
    fn absent_override_leaves_base_writable_and_unmodified() {
        let resolve = |base| EffectiveSetting::resolve("SETTING", None, base);
        let field = resolve(Some(("saved", 17)));
        assert_eq!(field.source(), SettingSource::Admin);
        assert!(field.admin_writable());
        assert_eq!(field.saved_at(), Some(17));
        assert_eq!(field.into_value(), Some("saved"));
        let field = resolve(None);
        assert_eq!(field.source(), SettingSource::Unset);
        assert!(field.admin_writable());
        assert_eq!(field.saved_at(), None);
        assert_eq!(field.into_value(), None);
    }

    #[test]
    fn debug_omits_the_value() {
        let field =
            EffectiveSetting::resolve("SETTING", Some("private-value"), Some(("saved", 17)));
        let diagnostic = format!("{field:?}");
        assert!(diagnostic.contains("Environment(\"SETTING\")"));
        assert!(!diagnostic.contains("private-value"));
        assert!(!diagnostic.contains("saved"));
    }
}
