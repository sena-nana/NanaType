use std::fmt;
use std::sync::Arc;

use nana_ui_css::{CssDiag, DiagCode, DiagSeverity, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleDiagnosticCode {
    /// A tokenizer, parser, selector, value, variable, or at-rule diagnostic
    /// emitted by NanaUI itself.
    Css(DiagCode),
    InvalidPart,
    InvalidProperty,
    InvalidSelector,
    UnsupportedSelector,
    InvalidValue,
    CapabilityDenied,
    SemanticSafety,
    UnsupportedVariableScope,
    BudgetExceeded,
    Resource,
    UnsupportedContainer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleDiagnostic {
    pub severity: StyleSeverity,
    pub code: StyleDiagnosticCode,
    pub file: Arc<str>,
    pub span: Span,
    pub message: String,
}

impl StyleDiagnostic {
    pub fn error(
        file: impl Into<Arc<str>>,
        code: StyleDiagnosticCode,
        span: Span,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: StyleSeverity::Error,
            code,
            file: file.into(),
            span,
            message: message.into(),
        }
    }

    pub fn warning(
        file: impl Into<Arc<str>>,
        code: StyleDiagnosticCode,
        span: Span,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: StyleSeverity::Warning,
            code,
            file: file.into(),
            span,
            message: message.into(),
        }
    }

    pub fn from_css(file: &Arc<str>, diagnostic: CssDiag) -> Self {
        let severity = match diagnostic.severity {
            DiagSeverity::Error => StyleSeverity::Error,
            DiagSeverity::Warning => StyleSeverity::Warning,
        };
        Self {
            severity,
            code: StyleDiagnosticCode::Css(diagnostic.code),
            file: Arc::clone(file),
            span: diagnostic.span,
            message: diagnostic.message,
        }
    }

    /// Resolve this diagnostic to NanaUI's 1-based line and column.
    pub fn line_col(&self, source: &str) -> (usize, usize) {
        self.span.line_col(source)
    }

    pub fn is_error(&self) -> bool {
        self.severity == StyleSeverity::Error
    }
}

impl fmt::Display for StyleDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            StyleSeverity::Error => "error",
            StyleSeverity::Warning => "warning",
        };
        write!(
            formatter,
            "{severity}[{:?}] {} ({}..{}): {}",
            self.code, self.file, self.span.start, self.span.end, self.message
        )
    }
}

impl std::error::Error for StyleDiagnostic {}
