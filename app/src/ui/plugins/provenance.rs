//! Package provenance, signature status, and content fingerprint formatting.

/// What a package's signature check found, as a line of copy.
pub fn integrity_label(
    ui: crate::ui::Stage,
    status: &Result<Option<nanatype_theme::SealStatus>, String>,
) -> String {
    match status {
        Ok(Some(s)) => format!(
            "{} · {} · {} {}",
            ui.now_t("package-signature-valid"),
            fingerprint(&s.fingerprint),
            s.protected.len(),
            ui.now_t("package-protected-files")
        ),
        Ok(None) => ui.now_t("package-unsigned"),
        Err(error) => format!("{}: {error}", ui.now_t("package-integrity-failed")),
    }
}

/// Where an installed package comes from, as the package lists show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// Shipped inside NanaType.
    Builtin,
    /// Imported from a file or folder; nothing vouches for its source.
    ThirdParty,
    /// Its seal no longer matches its files.
    Tampered,
}

impl Provenance {
    pub fn of(
        origin: &nanatype_theme::SkinOrigin,
        integrity: &Result<Option<nanatype_theme::SealStatus>, String>,
    ) -> Self {
        use nanatype_theme::SkinOrigin;
        match origin {
            SkinOrigin::Builtin => Self::Builtin,
            _ if integrity.is_err() => Self::Tampered,
            SkinOrigin::Directory(_) | SkinOrigin::Archive(_) => Self::ThirdParty,
        }
    }
}

/// The source badge: built-in, third-party, or the failed integrity check.
pub fn provenance_label(
    ui: crate::ui::Stage,
    provenance: Provenance,
    integrity: &Result<Option<nanatype_theme::SealStatus>, String>,
) -> String {
    match provenance {
        Provenance::Builtin => ui.now_t("package-source-builtin"),
        Provenance::ThirdParty => ui.now_t("package-source-third-party"),
        Provenance::Tampered => integrity_label(ui, integrity),
    }
}

pub fn fingerprint(hash: &str) -> String {
    hash.as_bytes()
        .chunks(8)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}
