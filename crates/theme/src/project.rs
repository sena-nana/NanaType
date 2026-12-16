//! Auditable package projects and selective, detached Ed25519 seals.
use crate::{FileError, PACKAGE_MANIFEST, PackageManifest, SkinFiles, clean_path};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use nanatype_model::codec::hex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
};

pub const INTEGRITY_FILE: &str = "package.integrity.json";
const DOMAIN: &[u8] = b"NanaType package seal v1\0";
fn error(message: impl ToString) -> FileError {
    FileError::Io(message.to_string())
}
fn unhex<const N: usize>(text: &str) -> Result<[u8; N], FileError> {
    nanatype_model::codec::unhex(text).ok_or_else(|| error("invalid seal encoding"))
}
fn local(path: &str) -> bool {
    !path.starts_with("pkg:") && !path.starts_with("dependencies/") && path != INTEGRITY_FILE
}

#[derive(Clone)]
pub struct SealIdentity(SigningKey);
impl SealIdentity {
    pub fn generate() -> Result<Self, FileError> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(error)?;
        Ok(Self::from_bytes(bytes))
    }
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(SigningKey::from_bytes(&bytes))
    }
    /// Host-only key persistence. Never write these bytes into a package.
    pub fn secret_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }
    pub fn fingerprint(&self) -> String {
        blake3::hash(self.0.verifying_key().as_bytes())
            .to_hex()
            .to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageSeal {
    pub format: u32,
    pub public_key: String,
    pub protected: BTreeMap<String, String>,
    pub editable: BTreeSet<String>,
    pub signature: String,
}
impl PackageSeal {
    fn message(&self) -> Result<Vec<u8>, FileError> {
        let mut message = DOMAIN.to_vec();
        message.extend(
            serde_json::to_vec(&(
                self.format,
                &self.public_key,
                &self.protected,
                &self.editable,
            ))
            .map_err(error)?,
        );
        Ok(message)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealStatus {
    pub fingerprint: String,
    pub protected: BTreeSet<String>,
    pub editable: BTreeSet<String>,
}
pub fn verify_integrity(files: &dyn SkinFiles) -> Result<Option<SealStatus>, FileError> {
    if !files.exists(INTEGRITY_FILE) {
        return Ok(None);
    }
    if files.file_len(INTEGRITY_FILE)? > 512 * 1024 {
        return Err(error("seal exceeds budget"));
    }
    let seal: PackageSeal = serde_json::from_slice(&files.read(INTEGRITY_FILE)?).map_err(error)?;
    if seal.format != 1
        || seal.protected.len() + seal.editable.len() > 4096
        || !seal.protected.contains_key(PACKAGE_MANIFEST)
    {
        return Err(error("invalid seal policy"));
    }
    let mut inventory = BTreeSet::new();
    for path in seal.protected.keys().chain(seal.editable.iter()) {
        if clean_path(path)? != *path || !local(path) || !inventory.insert(path.clone()) {
            return Err(error("invalid or overlapping seal paths"));
        }
    }
    let actual: BTreeSet<_> = files.list().into_iter().filter(|p| local(p)).collect();
    if inventory != actual {
        return Err(error("package file inventory differs from signed policy"));
    }
    let mut total = 0;
    for path in &actual {
        let bytes = files.file_len(path)?;
        total += bytes;
        if bytes > crate::MAX_FILE_BYTES || total > crate::MAX_PACKAGE_BYTES {
            return Err(error("signed package exceeds resource budget"));
        }
    }
    let key = VerifyingKey::from_bytes(&unhex::<32>(&seal.public_key)?).map_err(error)?;
    key.verify_strict(
        &seal.message()?,
        &Signature::from_bytes(&unhex::<64>(&seal.signature)?),
    )
    .map_err(|_| error("package signature is invalid"))?;
    for (path, expected) in &seal.protected {
        if files.file_len(path)? > crate::MAX_FILE_BYTES {
            return Err(error("protected file exceeds budget"));
        }
        let actual_hash = blake3::Hash::from_bytes(files.hash_file(path)?);
        if actual_hash.to_hex().as_str() != expected {
            return Err(error(format!("protected file was modified: {path}")));
        }
    }
    Ok(Some(SealStatus {
        fingerprint: blake3::hash(key.as_bytes()).to_hex().to_string(),
        protected: seal.protected.into_keys().collect(),
        editable: seal.editable,
    }))
}

#[derive(Debug, Default)]
struct HashCache(std::sync::Mutex<BTreeMap<String, [u8; 32]>>);

impl Clone for HashCache {
    fn clone(&self) -> Self {
        Self(std::sync::Mutex::new(
            self.0.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        ))
    }
}

/// Immutable, bounded snapshots avoid authorisation/read time-of-check races.
#[derive(Debug, Clone, Default)]
pub struct PackageProject {
    pub files: BTreeMap<String, Vec<u8>>,
    hashes: HashCache,
}
impl SkinFiles for PackageProject {
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        self.slice(path).map(<[u8]>::to_vec)
    }
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        self.slice(path).map(|b| b.len() as u64)
    }
    fn exists(&self, path: &str) -> bool {
        clean_path(path).is_ok_and(|p| self.files.contains_key(&p))
    }
    fn hash_file(&self, path: &str) -> Result<[u8; 32], FileError> {
        let bytes = self.slice(path)?;
        Ok(*blake3::hash(bytes).as_bytes())
    }
    fn list(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
}
impl PackageProject {
    /// Borrow a file's raw bytes without copying.
    pub fn slice(&self, path: &str) -> Result<&[u8], FileError> {
        let clean = clean_path(path)?;
        self.files
            .get(&clean)
            .map(Vec::as_slice)
            .ok_or_else(|| FileError::Missing(path.into()))
    }

    /// Borrow a UTF-8 file's text without copying.
    pub fn text(&self, path: &str) -> Result<&str, FileError> {
        std::str::from_utf8(self.slice(path)?).map_err(error)
    }

    /// Cached BLAKE3 digest of `path`, populated lazily on first query and
    /// updated by [`PackageProject::set`]. Note: callers mutating `files`
    /// directly should call [`PackageProject::invalidate_hashes`].
    pub fn cached_hash(&self, path: &str) -> Result<[u8; 32], FileError> {
        let clean = clean_path(path)?;
        if let Some(hash) = self
            .hashes
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&clean)
            .copied()
        {
            return Ok(hash);
        }
        let hash = *blake3::hash(self.slice(&clean)?).as_bytes();
        self.hashes
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(clean, hash);
        Ok(hash)
    }

    /// Clear cached file hashes (call after direct mutations to `files`).
    pub fn invalidate_hashes(&self) {
        self.hashes
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
    pub fn capture_with_status(
        files: &dyn SkinFiles,
    ) -> Result<(Self, Option<SealStatus>), FileError> {
        let project = Self::read_all(files)?;
        let status = verify_integrity(&project)?;
        Ok((project, status))
    }

    pub fn verify_dependency_seals(
        &self,
    ) -> Result<BTreeMap<String, Option<SealStatus>>, FileError> {
        let mut dep_ids = BTreeSet::new();
        for path in self.files.keys() {
            if let Some(rest) = path.strip_prefix("dependencies/")
                && let Some((id, _)) = rest.split_once('/')
            {
                dep_ids.insert(id.to_owned());
            }
        }
        let mut seals = BTreeMap::new();
        for id in dep_ids {
            let prefix = format!("dependencies/{id}/");
            let mut dep_files = Self::default();
            for (path, bytes) in &self.files {
                if let Some(rel) = path.strip_prefix(&prefix) {
                    dep_files.files.insert(rel.to_owned(), bytes.clone());
                }
            }
            seals.insert(id, verify_integrity(&dep_files)?);
        }
        Ok(seals)
    }

    pub fn capture(files: &dyn SkinFiles) -> Result<Self, FileError> {
        Self::capture_with_status(files).map(|(project, _)| project)
    }
    /// Every file within budget, without requiring a valid seal: the editor
    /// opens broken packages to repair them.
    pub fn read_all(files: &dyn SkinFiles) -> Result<Self, FileError> {
        let mut project = Self::default();
        let paths = files.list();
        if paths.len() > 4096 {
            return Err(error("too many project files"));
        }
        let mut total = 0;
        for path in paths {
            let size = files.file_len(&path)?;
            total += size;
            if size > crate::MAX_FILE_BYTES || total > crate::MAX_PACKAGE_BYTES {
                return Err(error("project resource budget exceeded"));
            }
            let target = crate::registry::bundled_path(&path)?;
            let bytes = files.read(&path)?;
            if bytes.len() as u64 != size {
                return Err(error("package changed during snapshot"));
            }
            if project.files.insert(target, bytes).is_some() {
                return Err(error("duplicate project file"));
            }
        }
        Ok(project)
    }
    pub fn digest(&self) -> String {
        let mut hash = blake3::Hasher::new();
        hash.update(b"NanaType activation v1\0");
        for (path, bytes) in &self.files {
            hash.update(&(path.len() as u64).to_le_bytes());
            hash.update(path.as_bytes());
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
        hash.finalize().to_hex().to_string()
    }
    pub fn manifest(&self) -> Result<PackageManifest, FileError> {
        PackageManifest::read(self)
    }
    pub fn can_edit(&self, path: &str) -> bool {
        if path.starts_with("dependencies/") || path == INTEGRITY_FILE {
            return false;
        }
        match verify_integrity(self) {
            Ok(None) => true,
            Ok(Some(seal)) => seal.editable.contains(path),
            Err(_) => false,
        }
    }
    pub fn set(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), FileError> {
        let path = clean_path(path)?;
        if !self.can_edit(&path) {
            return Err(error(
                "file is protected; create an unsigned copy to edit it",
            ));
        }
        let previous = self.files.insert(path.clone(), bytes);
        if let Err(error) = self.check_budget() {
            if let Some(bytes) = previous {
                self.files.insert(path, bytes);
            } else {
                self.files.remove(&path);
            }
            return Err(error);
        }
        self.hashes
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&path);
        Ok(())
    }
    pub fn check_budget(&self) -> Result<(), FileError> {
        if self.files.len() > 4096
            || self
                .files
                .values()
                .any(|b| b.len() as u64 > crate::MAX_FILE_BYTES)
            || self.files.values().map(|b| b.len() as u64).sum::<u64>() > crate::MAX_PACKAGE_BYTES
        {
            return Err(error("project resource budget exceeded"));
        }
        let mut paths = BTreeSet::new();
        for path in self.files.keys() {
            if clean_path(path)? != *path || !paths.insert(path.to_lowercase()) {
                return Err(error("unsafe or colliding project paths"));
            }
        }
        Ok(())
    }
    pub fn seal(
        &mut self,
        identity: &SealIdentity,
        protected: &BTreeSet<String>,
    ) -> Result<SealStatus, FileError> {
        self.check_budget()?;
        let mut selected = protected.clone();
        selected.insert(PACKAGE_MANIFEST.into());
        if selected
            .iter()
            .any(|p| !local(p) || !self.files.contains_key(p))
        {
            return Err(error("unknown protected file"));
        }
        let mut seal = PackageSeal {
            format: 1,
            public_key: hex(identity.0.verifying_key().as_bytes()),
            protected: BTreeMap::new(),
            editable: BTreeSet::new(),
            signature: String::new(),
        };
        for (path, bytes) in self.files.iter().filter(|(p, _)| local(p)) {
            if selected.contains(path) {
                seal.protected
                    .insert(path.clone(), blake3::hash(bytes).to_hex().to_string());
            } else {
                seal.editable.insert(path.clone());
            }
        }
        seal.signature = hex(&identity.0.sign(&seal.message()?).to_bytes());
        self.files.insert(
            INTEGRITY_FILE.into(),
            serde_json::to_vec_pretty(&seal).map_err(error)?,
        );
        self.hashes
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(INTEGRITY_FILE);
        verify_integrity(self)?.ok_or_else(|| error("seal was not created"))
    }
    /// Strip TypeScript (`<script setup lang="ts">`) from any `.vue` files in the
    /// project into pure JS `<script setup>` before packaging or sealing.
    pub fn strip_typescript(&mut self) -> Result<bool, FileError> {
        let vue_paths: Vec<String> = self
            .files
            .keys()
            .filter(|p| p.ends_with(".vue"))
            .cloned()
            .collect();
        let mut changed = false;
        for path in vue_paths {
            let text = std::str::from_utf8(&self.files[&path]).map_err(error)?;
            if !crate::ts_strip::sfc_has_typescript(text) {
                continue;
            }
            let stripped = crate::ts_strip::strip_sfc_typescript(&path, text)?;
            self.files.insert(path.clone(), stripped.into_bytes());
            changed = true;
        }
        if changed {
            self.check_budget()?;
            self.invalidate_hashes();
        }
        Ok(changed)
    }
    pub fn export(&self, dest: &Path) -> Result<(), FileError> {
        self.check_budget()?;
        self.manifest()?;
        let sealed = verify_integrity(self)?;
        let has_ts = self.files.iter().any(|(path, bytes)| {
            path.ends_with(".vue")
                && std::str::from_utf8(bytes).is_ok_and(crate::ts_strip::sfc_has_typescript)
        });
        if has_ts {
            if sealed.is_some() {
                return Err(error(
                    "signed package contains untranspiled TypeScript; strip TypeScript before sealing",
                ));
            }
            let mut clean = self.clone();
            clean.strip_typescript()?;
            return clean.write_zip(dest);
        }
        self.write_zip(dest)
    }
    /// The files as a zip, unchecked (drafts may be unfinished).
    pub fn write_zip(&self, dest: &Path) -> Result<(), FileError> {
        self.write_zip_comment(dest, "")
    }

    pub(crate) fn write_zip_comment(&self, dest: &Path, comment: &str) -> Result<(), FileError> {
        write_zip_atomic(dest, comment, |zip| {
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (path, bytes) in &self.files {
                zip.start_file(path, options).map_err(error)?;
                zip.write_all(bytes).map_err(error)?;
            }
            Ok(())
        })
    }
}

pub(crate) fn write_zip_atomic(
    dest: &Path,
    comment: &str,
    write_entries: impl FnOnce(&mut zip::ZipWriter<&mut std::fs::File>) -> Result<(), FileError>,
) -> Result<(), FileError> {
    nanatype_model::write_atomic_with(
        dest,
        |file| {
            let mut zip = zip::ZipWriter::new(file);
            if !comment.is_empty() {
                zip.set_comment(comment).map_err(error)?;
            }
            write_entries(&mut zip)?;
            zip.finish().map_err(error)?;
            Ok(())
        },
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> PackageProject {
        PackageProject {
            files: BTreeMap::from([
                (PACKAGE_MANIFEST.into(),b"format=1\nschema=5\nid='mixed.test'\nversion='1.0.0'\ncapabilities=['skin','resources','template','script']\nauthor='Author'\ncreated_at='2026-10-19'\nlicensed_to='Studio'\n".to_vec()),
                ("skin.toml".into(),b"[chrome]\naccent='#123456'\n".to_vec()),
                ("templates/widget.vue".into(),b"<script setup>\nimport { reactive } from '@nanatype/vue';\nconst s = reactive({ ok: true });\n</script>\n<template><Text id=\"t\">{{ state.ok }}</Text></template>\n".to_vec()),
                ("notes.txt".into(),b"editable".to_vec()),
            ]),
            ..Default::default()
        }
    }
    #[test]
    fn selective_seals_detect_tampering_and_preserve_editable_files() {
        let mut p = project();
        let key = SealIdentity::generate().unwrap();
        let status = p
            .seal(&key, &BTreeSet::from(["templates/widget.vue".into()]))
            .unwrap();
        assert_eq!(status.fingerprint, key.fingerprint());
        p.set("notes.txt", b"changed".to_vec()).unwrap();
        assert!(verify_integrity(&p).unwrap().is_some());
        assert!(
            p.set(
                "templates/widget.vue",
                b"<template><Text id=\"t\">evil</Text></template>".to_vec()
            )
            .is_err()
        );
        p.files
            .insert("templates/widget.vue".into(), b"tampered".to_vec());
        assert!(verify_integrity(&p).is_err());
    }
    #[test]
    fn seals_cover_metadata_policy_and_inventory_but_never_hide_source() {
        let mut p = project();
        p.seal(&SealIdentity::generate().unwrap(), &BTreeSet::new())
            .unwrap();
        assert!(
            p.read("templates/widget.vue")
                .unwrap()
                .starts_with(b"<script setup>")
        );
        let mut extra = p.clone();
        extra.files.insert(
            "templates/extra.vue".into(),
            b"<template><Text id=\"x\">x</Text></template>".to_vec(),
        );
        assert!(verify_integrity(&extra).is_err());
        p.files
            .get_mut(PACKAGE_MANIFEST)
            .unwrap()
            .extend(b"# edited");
        assert!(verify_integrity(&p).is_err());
    }
    #[test]
    fn signed_mixed_packages_roundtrip_without_rewriting_signed_bytes() {
        let mut p = project();
        p.seal(
            &SealIdentity::generate().unwrap(),
            &BTreeSet::from(["templates/widget.vue".into()]),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("mixed.ntpkg");
        p.export(&zip).unwrap();
        let mut registry = crate::SkinRegistry::new(Some(dir.path().join("installed")), "1.0.0");
        registry.install(&zip).unwrap();
        let exported = dir.path().join("export.ntpkg");
        registry.export("mixed.test", &exported).unwrap();
        let restored =
            PackageProject::capture(&*registry.inspect_package_archive(&exported).unwrap())
                .unwrap();
        assert_eq!(restored.files, p.files);
        assert_eq!(restored.digest(), p.digest());
    }
    #[test]
    fn metadata_dates_and_signature_policy_are_validated() {
        let mut manifest = project().manifest().unwrap();
        for valid in ["", "2024-02-29", "2026-10-19", "2000-02-29"] {
            manifest.created_at = valid.into();
            assert!(manifest.validate().is_ok(), "{valid}");
        }
        for invalid in [
            "2026-02-29",
            "1900-02-29",
            "2026-13-01",
            "2026-01-00",
            "中中ab12",
            "2026-1-01",
        ] {
            manifest.created_at = invalid.into();
            assert!(manifest.validate().is_err(), "{invalid}");
        }
        manifest.created_at.clear();
        manifest.licensed_to = "a".repeat(1025);
        assert!(manifest.validate().is_err());
        let mut p = project();
        p.seal(
            &SealIdentity::generate().unwrap(),
            &BTreeSet::from(["templates/widget.vue".into()]),
        )
        .unwrap();
        let mut seal: PackageSeal = serde_json::from_slice(&p.files[INTEGRITY_FILE]).unwrap();
        seal.protected.remove("templates/widget.vue");
        seal.editable.insert("templates/widget.vue".into());
        p.files
            .insert(INTEGRITY_FILE.into(), serde_json::to_vec(&seal).unwrap());
        assert!(
            verify_integrity(&p).is_err(),
            "changing the signed protection policy must fail"
        );
    }
    #[test]
    fn rejected_edits_leave_the_original_project_intact() {
        let mut p = project();
        let original = p.files.clone();
        assert!(
            p.set("NOTES.txt", b"conflicting filename".to_vec())
                .is_err()
        );
        assert_eq!(p.files, original);
    }

    #[test]
    fn export_strips_typescript_so_installed_ntpkg_compiles_without_lang_ts() {
        let ts_vue = br#"<script setup lang="ts">
import { defineMeta, reactive, onEvent } from '@nanatype/vue';

interface State { count: number }

defineMeta({ name: "TS Counter", default_size: [280, 120] });
const state = reactive<State>({ count: 0 });
onEvent("line_start", () => { state.count += 1; });
</script>
<template>
  <NanaFrame>
    <NanaStat label="Count" :value="state.count" />
  </NanaFrame>
</template>
"#;
        let project = PackageProject {
            files: BTreeMap::from([
                (
                    PACKAGE_MANIFEST.into(),
                    b"format=1\nschema=5\nid='example.ts'\nversion='1.0.0'\ncapabilities=['template','script']\n"
                        .to_vec(),
                ),
                ("templates/counter.vue".into(), ts_vue.to_vec()),
            ]),
            ..Default::default()
        };
        // Runtime loader must reject the untranspiled TS source
        assert!(crate::load_templates_bundle(&project).is_err());

        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("ts.ntpkg");
        project.export(&archive).unwrap();

        let mut registry = crate::SkinRegistry::new(Some(dir.path().join("installed")), "1.0.0");
        registry.install(&archive).unwrap();
        let files = registry.package_files("example.ts").unwrap();
        let exported_vue = String::from_utf8(files.read("templates/counter.vue").unwrap()).unwrap();
        assert!(!crate::sfc_has_typescript(&exported_vue));
        let bundle = crate::load_templates_bundle(&*files).unwrap();
        assert!(bundle.templates.contains_key("counter"));
    }
}
