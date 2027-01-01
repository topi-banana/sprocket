use crate::diagnostic::Severity;

/// Nullability assumed when neither `@Nullable` nor `@NonNull` is present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nullability {
    Nullable,
    NonNull,
}

/// Shorthand for [`Nullability`] matching the rule configuration shape.
pub type P = Nullability;

/// How the nullability rule treats declarations without a nullability
/// annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NullabilityRule {
    /// Require `@Nullable` or `@NonNull` on every reference-typed declaration.
    Enforce,
    /// Treat unannotated declarations as the given nullability.
    Default(Nullability),
}

/// Shorthand for [`NullabilityRule`] matching the rule configuration shape.
pub type Rule = NullabilityRule;

/// Severity level for a configurable lint rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LintLevel {
    Allow,
    Warn,
    Deny,
}

impl LintLevel {
    pub(crate) const fn is_enabled(self) -> bool {
        !matches!(self, Self::Allow)
    }

    pub(crate) const fn severity(self) -> Severity {
        match self {
            Self::Allow | Self::Warn => Severity::Warning,
            Self::Deny => Severity::Error,
        }
    }
}

/// Linter configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinterConfig {
    pub unused_variables: bool,
    pub empty_block: bool,
    pub naming: bool,
    pub type_errors: bool,
    /// How missing `@Nullable`/`@NonNull` annotations are handled.
    pub nullability: NullabilityRule,
    /// Severity of nullability diagnostics; [`LintLevel::Allow`] disables the
    /// rule.
    pub nullability_level: LintLevel,
}

impl Default for LinterConfig {
    fn default() -> Self {
        Self {
            unused_variables: true,
            empty_block: true,
            naming: true,
            type_errors: true,
            nullability: NullabilityRule::Default(Nullability::NonNull),
            nullability_level: LintLevel::Deny,
        }
    }
}
