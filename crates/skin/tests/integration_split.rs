//! Cross-crate integration tests migrated from the monolithic `nanatype-theme` crate
//! to exercise `nanatype-pkg`, `nanatype-wgsl`, `nanatype-template`, and `nanatype-skin`
//! together with built-in skins and `strokes.nthz`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use nanatype_pkg::{
    DataAccess, DataFormat, DataValue, DirFiles, FileError, Meta, PACKAGE_FORMAT, PACKAGE_MANIFEST,
    PackageCapability, PackageManifest, PackageProject, SKIN_SCHEMA, SOUNDS_MANIFEST, SealIdentity,
    SkinFiles, SkinOrigin, StrokeData, load_data, qualify_resources, resolve_data,
};
use nanatype_skin::{SkinRegistry, check_skin_template_compat, load, resolve_template};
use nanatype_template::{
    BindingNamespace, KitComponent, PackageProjectTsExt, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE,
    TEMPLATE_HISTORY, TEMPLATE_NOW_PLAYING, TEMPLATE_SUPERCHAT_BOARD, TEMPLATE_TODO, TEMPLATE_VOTE,
    builtin_templates, load_templates_bundle, sfc_has_typescript, validate_override_params,
};

const STROKES: &[u8] = include_bytes!("../builtin/love_letter/strokes.nthz");

fn put(
    root: &Path,
    id: &str,
    capabilities: Vec<PackageCapability>,
    dependencies: &[(&str, &str)],
    base: Option<&str>,
    skin: Option<&str>,
) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    let package = PackageManifest {
        format: PACKAGE_FORMAT,
        meta: Meta {
            id: id.into(),
            version: "1.0.0".into(),
            base: base.map(str::to_owned),
            ..Default::default()
        },
        capabilities,
        dependencies: dependencies
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        catalogue_order: 0,
        script: None,
        data: Default::default(),
        created_at: String::new(),
        licensed_to: String::new(),
        derived_from: String::new(),
    };
    fs::write(
        dir.join(PACKAGE_MANIFEST),
        toml::to_string_pretty(&package).unwrap(),
    )
    .unwrap();
    if let Some(skin) = skin {
        fs::write(dir.join("skin.toml"), skin).unwrap();
    }
}

fn write_data_package(root: &Path, id: &str, extra: &str) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(PACKAGE_MANIFEST),
        format!(
            "format=1\nschema=6\nid='{id}'\nversion='1.0.0'\ncapabilities=['resources']\n{extra}"
        ),
    )
    .unwrap();
}

#[test]
fn namespaces_require_declared_exact_dependencies_and_never_escape_roots() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "shared",
        vec![PackageCapability::Resources],
        &[],
        None,
        None,
    );
    fs::write(dir.path().join("shared/note.txt"), "shared").unwrap();
    put(
        dir.path(),
        "consumer",
        vec![PackageCapability::Skin],
        &[("shared", "1.0.0")],
        None,
        Some(""),
    );
    let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let files = registry.package_files("consumer").unwrap();
    assert_eq!(files.read("pkg:shared/note.txt").unwrap(), b"shared");
    for path in [
        "pkg:other/note.txt",
        "pkg:shared/../note.txt",
        "pkg:shared/C:/x",
        "https://example.com/file",
        "\\\\server\\file",
    ] {
        assert!(files.read(path).is_err(), "{path}");
    }
    assert!(
        registry
            .package_files("shared")
            .unwrap()
            .read("pkg:consumer/skin.toml")
            .is_err()
    );
    put(
        dir.path(),
        "consumer",
        vec![PackageCapability::Skin],
        &[("shared", "2.0.0")],
        None,
        Some(""),
    );
    assert!(registry.package_files("consumer").is_err());
}

#[test]
fn cycles_missing_dependencies_and_legacy_packages_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "a",
        vec![PackageCapability::Resources],
        &[("b", "1.0.0")],
        None,
        None,
    );
    put(
        dir.path(),
        "b",
        vec![PackageCapability::Resources],
        &[("a", "1.0.0")],
        None,
        None,
    );
    for id in ["a", "b"] {
        fs::write(dir.path().join(id).join("note.txt"), id).unwrap();
    }
    let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let error = registry.package_files("a").unwrap_err().to_string();
    assert!(error.contains("cyclic"), "{error}");
    put(
        dir.path(),
        "a",
        vec![PackageCapability::Resources],
        &[("absent", "1.0.0")],
        None,
        None,
    );
    assert!(registry.package_files("a").is_err());
    let mut package = PackageManifest::read(&DirFiles::new(dir.path().join("b"))).unwrap();
    package.meta.schema = SKIN_SCHEMA - 1;
    assert!(package.validate().is_err());
}

#[test]
fn full_exports_reinstall_offline_and_can_be_exported_again() {
    let dir = tempfile::tempdir().unwrap();
    let sources = dir.path().join("sources");
    put(
        &sources,
        "shared",
        vec![PackageCapability::Resources],
        &[],
        None,
        None,
    );
    fs::write(sources.join("shared/note.txt"), "portable").unwrap();
    put(
        &sources,
        "consumer",
        vec![PackageCapability::Skin],
        &[("shared", "1.0.0")],
        None,
        Some(""),
    );
    let registry = SkinRegistry::new(Some(sources), "1.0.0");
    let archive = dir.path().join("consumer.ntpkg");
    registry.export("consumer", &archive).unwrap();
    let mut offline = SkinRegistry::new(Some(dir.path().join("offline")), "1.0.0");
    offline.install(&archive).unwrap();
    assert_eq!(
        offline
            .load("consumer")
            .unwrap()
            .files
            .read("pkg:shared/note.txt")
            .unwrap(),
        b"portable"
    );
    let again = dir.path().join("again.ntpkg");
    offline.export("consumer", &again).unwrap();
    offline.inspect_archive(&again).unwrap();
}

#[test]
fn inherited_resources_keep_their_owner_despite_local_filename_collisions() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "base",
        vec![PackageCapability::Skin],
        &[],
        None,
        Some("[dialogue]\nbackground='same.png'\n"),
    );
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(4, 4)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    fs::write(dir.path().join("base/same.png"), png.into_inner()).unwrap();
    put(
        dir.path(),
        "child",
        vec![PackageCapability::Skin],
        &[("base", "1.0.0")],
        Some("base"),
        Some(""),
    );
    fs::write(dir.path().join("child/same.png"), b"not the base artwork").unwrap();
    let mut registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let loaded = registry.load("child").unwrap();
    assert_eq!(
        loaded.skin.dialogue.background.as_deref(),
        Some("pkg:base/same.png")
    );
    assert_ne!(
        loaded.files.read("same.png").unwrap(),
        loaded.files.read("pkg:base/same.png").unwrap()
    );
    assert!(registry.remove("base").is_err());
}

#[test]
fn renaming_a_skin_never_changes_its_rendering_contract() {
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(None, "1.0.0");
    for entry in registry.entries() {
        let original = registry.load(&entry.id).unwrap();
        let new_id = format!("renamed.{}", entry.id);
        let root = dir.path().join(&new_id);
        fs::create_dir_all(&root).unwrap();
        for path in original.files.list() {
            let dest = root.join(&path);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(dest, original.files.read(&path).unwrap()).unwrap();
        }
        let mut package = PackageManifest::read(&DirFiles::new(&root)).unwrap();
        package.meta.id = new_id;
        fs::write(
            root.join(PACKAGE_MANIFEST),
            toml::to_string_pretty(&package).unwrap(),
        )
        .unwrap();
        let mut expected = (*original.skin).clone();
        expected.meta.id = package.meta.id.clone();
        let loaded = load(
            Arc::new(DirFiles::new(&root)),
            SkinOrigin::Directory(root.clone()),
            &(),
            "1.0.0",
        )
        .unwrap();
        assert_eq!(*loaded.skin, expected, "{}", entry.id);
    }
}

#[test]
fn wrapped_function_packages_import_without_execution_or_skin_entries() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("wrapped.ntpkg");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    let metadata = "format=1\nschema=6\nid='example.function'\nversion='1.0.0'\ncapabilities=['template','script']\n";
    let vue = "<script setup>\nimport { reactive } from '@nanatype/vue';\nconst s = reactive({ n: 0 });\n</script>\n<template><Text id=\"t\">{{ state.n }}</Text></template>\n";
    for (path, bytes) in [
        ("wrapper/package.toml", metadata),
        ("wrapper/templates/counter.vue", vue),
    ] {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let mut registry = SkinRegistry::new(Some(dir.path().join("installed")), "1.0.0");
    registry.install(&archive).unwrap();
    assert!(
        registry
            .packages()
            .iter()
            .any(|(p, _)| p.meta.id == "example.function")
    );
    assert!(registry.entry("example.function").is_none());
    assert_eq!(
        registry
            .package_files("example.function")
            .unwrap()
            .read("templates/counter.vue")
            .unwrap(),
        vue.as_bytes()
    );
}

#[test]
fn package_budgets_are_checked_before_reading_large_resource_payloads() {
    #[derive(Debug)]
    struct Oversized;
    impl SkinFiles for Oversized {
        fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
            assert_eq!(
                path, PACKAGE_MANIFEST,
                "oversized payload must never be read"
            );
            Ok(
                b"format=1\nschema=6\nid='large'\nversion='1.0.0'\ncapabilities=['resources']\n"
                    .to_vec(),
            )
        }
        fn file_len(&self, path: &str) -> Result<u64, FileError> {
            Ok(if path == PACKAGE_MANIFEST {
                100
            } else {
                nanatype_pkg::MAX_FILE_BYTES + 1
            })
        }
        fn list(&self) -> Vec<String> {
            vec![PACKAGE_MANIFEST.into(), "payload.bin".into()]
        }
    }
    assert!(
        SkinRegistry::new(None, "1.0.0")
            .resolve_package(Arc::new(Oversized))
            .is_err()
    );
}

#[test]
fn builtin_manifests_parse_strictly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("builtin");
    let mut count = 0;
    for dir in fs::read_dir(root).unwrap() {
        let path = dir.unwrap().path().join(PACKAGE_MANIFEST);
        if path.exists() {
            let text = fs::read_to_string(&path).unwrap();
            PackageManifest::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            count += 1;
        }
    }
    assert_eq!(count, SkinRegistry::new(None, "1.0.0").entries().len());
}

#[test]
fn capabilities_must_match_content() {
    let dir = tempfile::tempdir().unwrap();
    let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let fails = |id: &str| registry.package_files(id).unwrap_err().to_string();
    put(
        dir.path(),
        "styleless",
        vec![PackageCapability::Skin],
        &[],
        None,
        None,
    );
    assert!(fails("styleless").contains("skin.toml"));
    put(
        dir.path(),
        "undeclared",
        vec![PackageCapability::Resources],
        &[],
        None,
        Some(""),
    );
    assert!(fails("undeclared").contains("skin.toml"));
    put(
        dir.path(),
        "empty",
        vec![PackageCapability::Resources],
        &[],
        None,
        None,
    );
    assert!(fails("empty").contains("resource files"));
    fs::write(dir.path().join("empty/note.txt"), "now shipped").unwrap();
    assert!(registry.package_files("empty").is_ok());
    fs::create_dir_all(dir.path().join("script")).unwrap();
    fs::write(
        dir.path().join("script").join(PACKAGE_MANIFEST),
        "format=1\nschema=6\nid='script'\nversion='1.0.0'\ncapabilities=['script']\n",
    )
    .unwrap();
    assert!(fails("script").contains("templates/*.vue"));
    fs::create_dir_all(dir.path().join("script/templates")).unwrap();
    fs::write(
        dir.path().join("script/templates/widget.vue"),
        "<script setup>\nimport { reactive } from '@nanatype/vue';\nconst s = reactive({ ok: true });\n</script>\n<template><Text id=\"t\">{{ state.ok }}</Text></template>\n",
    )
    .unwrap();
    assert!(registry.package_files("script").is_ok());
}

#[test]
fn inherited_sounds_and_portrait_variants_keep_their_owner() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "base",
        vec![PackageCapability::Skin],
        &[],
        None,
        Some(
            "[sounds]\nopen='open.wav'\nadvance='next.wav'\nse={ding='ding.wav'}\n\
             [sounds.typing]\nfiles=['key.wav']\n\
             [sounds.keys]\nfiles=['press.wav']\nenter='enter.wav'\nbackspace='back.wav'\n\
             [dialogue.portrait]\nvariants={smile='smile.png'}\n",
        ),
    );
    let mut table: toml::Table =
        toml::from_str(&fs::read_to_string(dir.path().join("base/skin.toml")).unwrap()).unwrap();
    qualify_resources(&mut table, "base");
    let sounds = &table["sounds"];
    assert_eq!(sounds["open"].as_str(), Some("pkg:base/open.wav"));
    assert_eq!(sounds["advance"].as_str(), Some("pkg:base/next.wav"));
    assert_eq!(sounds["se"]["ding"].as_str(), Some("pkg:base/ding.wav"));
    assert_eq!(
        sounds["typing"]["files"][0].as_str(),
        Some("pkg:base/key.wav")
    );
    assert_eq!(
        sounds["keys"]["files"][0].as_str(),
        Some("pkg:base/press.wav")
    );
    assert_eq!(sounds["keys"]["enter"].as_str(), Some("pkg:base/enter.wav"));
    assert_eq!(
        sounds["keys"]["backspace"].as_str(),
        Some("pkg:base/back.wav")
    );
    assert_eq!(
        table["dialogue"]["portrait"]["variants"]["smile"].as_str(),
        Some("pkg:base/smile.png")
    );
}

#[test]
fn standalone_template_package_validates_and_resolves_against_any_skin() {
    let dir = tempfile::tempdir().unwrap();
    let pkg_dir = dir.path().join("mini_player");
    fs::create_dir_all(&pkg_dir).unwrap();

    let pkg_toml = "\
format = 1
schema = 6
id = \"user.mini_player\"
version = \"1.0.0\"
capabilities = [\"template\"]
";
    fs::write(pkg_dir.join(PACKAGE_MANIFEST), pkg_toml).unwrap();
    let files = DirFiles::new(&pkg_dir);
    let manifest = PackageManifest::read(&files).unwrap();
    assert!(manifest.validate_content(&files).is_err());

    let sfc = r#"<script setup>
defineMeta({
  default_size: [320, 96],
  overscan: 4,
});
</script>
<template>
  <NanaCard id="card">
    <Text id="title" role="heading">{{ media.title }}</Text>
  </NanaCard>
</template>
"#;
    fs::create_dir_all(pkg_dir.join("templates")).unwrap();
    fs::write(pkg_dir.join("templates/user.mini_player.compact.vue"), sfc).unwrap();
    manifest.validate_content(&files).unwrap();
    let bundle = load_templates_bundle(&files).unwrap();
    let expected_id = "user.mini_player/user.mini_player.compact";
    assert!(bundle.templates.contains_key(expected_id));

    let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let parchment = registry.load("nanatype.parchment").unwrap().skin;
    let resolved = resolve_template(expected_id, &parchment, Some(&bundle.templates)).unwrap();
    assert!(!resolved.from_skin_override);
    assert_eq!(resolved.owner_package.as_deref(), Some("user.mini_player"));
    assert_eq!(
        resolved.design_system.palette.accent,
        parchment.palette().accent
    );

    let no_cap_dir = dir.path().join("no_cap");
    fs::create_dir_all(no_cap_dir.join("templates")).unwrap();
    fs::write(
        no_cap_dir.join(PACKAGE_MANIFEST),
        "format = 1\nschema = 6\nid = \"user.no_cap\"\nversion = \"1.0.0\"\ncapabilities = [\"resources\"]\n",
    )
    .unwrap();
    fs::write(no_cap_dir.join("note.txt"), "hi").unwrap();
    fs::write(
        no_cap_dir.join("templates/user.mini_player.compact.vue"),
        sfc,
    )
    .unwrap();
    let no_cap_files = DirFiles::new(&no_cap_dir);
    let no_cap_manifest = PackageManifest::read(&no_cap_files).unwrap();
    assert!(no_cap_manifest.validate_content(&no_cap_files).is_err());
}

#[test]
fn signed_mixed_packages_roundtrip_without_rewriting_signed_bytes() {
    let mut p = PackageProject::default();
    p.files = BTreeMap::from([
        (PACKAGE_MANIFEST.into(), b"format=1\nschema=6\nid='mixed.test'\nversion='1.0.0'\ncapabilities=['skin','resources','template','script']\nauthor='Author'\ncreated_at='2026-10-19'\nlicensed_to='Studio'\n".to_vec()),
        ("skin.toml".into(), b"[chrome]\naccent='#123456'\n".to_vec()),
        ("templates/widget.vue".into(), b"<script setup>\nimport { reactive } from '@nanatype/vue';\nconst s = reactive({ ok: true });\n</script>\n<template><Text id=\"t\">{{ state.ok }}</Text></template>\n".to_vec()),
        ("notes.txt".into(), b"editable".to_vec()),
    ]);
    p.seal(
        &SealIdentity::generate().unwrap(),
        &BTreeSet::from(["templates/widget.vue".into()]),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("mixed.ntpkg");
    p.export(&zip).unwrap();
    let mut registry = SkinRegistry::new(Some(dir.path().join("installed")), "1.0.0");
    registry.install(&zip).unwrap();
    let exported = dir.path().join("export.ntpkg");
    registry.export("mixed.test", &exported).unwrap();
    let restored =
        PackageProject::capture(&*registry.inspect_package_archive(&exported).unwrap()).unwrap();
    assert_eq!(restored.files, p.files);
    assert_eq!(restored.digest(), p.digest());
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
    let mut project = PackageProject::default();
    project.files = BTreeMap::from([
        (
            PACKAGE_MANIFEST.into(),
            b"format=1\nschema=6\nid='example.ts'\nversion='1.0.0'\ncapabilities=['template','script']\n"
                .to_vec(),
        ),
        ("templates/counter.vue".into(), ts_vue.to_vec()),
    ]);
    assert!(load_templates_bundle(&project).is_err());

    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("ts.ntpkg");
    project.export(&archive).unwrap();

    let mut registry = SkinRegistry::new(Some(dir.path().join("installed")), "1.0.0");
    registry.install(&archive).unwrap();
    let files = registry.package_files("example.ts").unwrap();
    let exported_vue = String::from_utf8(files.read("templates/counter.vue").unwrap()).unwrap();
    assert!(!sfc_has_typescript(&exported_vue));
    let bundle = load_templates_bundle(&*files).unwrap();
    assert!(bundle.templates.contains_key("example.ts/counter"));
}

#[test]
fn installed_sound_packs_are_listed_with_what_keeps_them_from_loading() {
    let dir = tempfile::tempdir().unwrap();
    let packages = dir.path().join("packages");
    let write = |id: &str, sounds: &str| {
        let root = packages.join(id);
        fs::create_dir_all(root.join("sounds")).unwrap();
        fs::write(
            root.join("package.toml"),
            format!(
                "format = 1\nschema = 6\nid = \"{id}\"\nversion = \"1.0.0\"\nmin_app = \"0.1.0\"\ncapabilities = [\"sounds\"]\n\n[name]\nen-US = \"Clicks\"\n"
            ),
        )
        .unwrap();
        fs::write(root.join(SOUNDS_MANIFEST), sounds).unwrap();
        fs::write(root.join("sounds/a.wav"), b"RIFF").unwrap();
    };
    write(
        "test.clicks",
        "[sounds.typing]\nfiles = [\"sounds/a.wav\"]\n",
    );
    write("test.broken", "[sounds]\nopen = \"sounds/missing.wav\"\n");
    let registry = SkinRegistry::new(Some(packages), "1.0.0");

    let ok = registry.sound_pack("test.clicks").unwrap();
    assert!(ok.errors.is_empty(), "{:?}", ok.errors);
    assert_eq!(ok.name["en-US"], "Clicks");
    assert_eq!(
        ok.pack.as_ref().unwrap().sounds.typing.files,
        ["sounds/a.wav"]
    );
    let pack = ok.pack.as_ref().unwrap();
    assert_eq!(pack.files.read("sounds/a.wav").unwrap(), b"RIFF");

    let broken = registry.sound_pack("test.broken").unwrap();
    assert!(broken.pack.is_none() && !broken.errors.is_empty());
    assert!(registry.entry("test.clicks").is_none());
}

#[test]
fn same_package_and_dependency_data_resolve_but_nothing_else_does() {
    let dir = tempfile::tempdir().unwrap();
    write_data_package(
        dir.path(),
        "example.words",
        "[data.common]\npath='common.json'\nformat='json'\nformat_version=1\nsource='s'\nlicense='l'\n",
    );
    fs::write(dir.path().join("example.words/common.json"), "[\"hello\"]").unwrap();
    fs::write(
        dir.path().join("example.words/private.json"),
        "[\"secret\"]",
    )
    .unwrap();
    write_data_package(
        dir.path(),
        "example.app",
        "[dependencies]\n'example.words'='1.0.0'\n[data.local]\npath='local.txt'\nformat='text'\nformat_version=1\nsource='s'\nlicense='l'\n",
    );
    fs::write(dir.path().join("example.app/local.txt"), "own").unwrap();
    let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let files = registry.package_files("example.app").unwrap();
    let (local, path) = resolve_data(&*files, "local").unwrap();
    assert_eq!(
        (local.format, path.as_str()),
        (DataFormat::Text, "local.txt")
    );
    let (_, path) = resolve_data(&*files, "pkg:example.words/common").unwrap();
    assert_eq!(path, "pkg:example.words/common.json");
    for reference in [
        "unknown",
        "pkg:example.words/private",
        "pkg:example.other/common",
        "pkg:example.words/../common",
        "../local",
        "C:/local",
        "https://example.com/data",
    ] {
        assert!(resolve_data(&*files, reference).is_err(), "{reference}");
    }
    write_data_package(
        dir.path(),
        "example.escape",
        "[data.x]\npath='../example.words/private.json'\nformat='json'\nformat_version=1\nsource='s'\nlicense='l'\n",
    );
    fs::write(dir.path().join("example.escape/note.txt"), "x").unwrap();
    assert!(registry.package_files("example.escape").is_err());
    write_data_package(
        dir.path(),
        "example.missing",
        "[data.x]\npath='absent.json'\nformat='json'\nformat_version=1\nsource='s'\nlicense='l'\n",
    );
    fs::write(dir.path().join("example.missing/note.txt"), "x").unwrap();
    assert!(registry.package_files("example.missing").is_err());
}

#[test]
fn plugin_access_is_limited_to_declared_reads_of_the_reviewed_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    write_data_package(
        dir.path(),
        "example.words",
        "[data.common]\npath='common.json'\nformat='json'\nformat_version=1\nsource='Word list'\nlicense='CC0-1.0'\n",
    );
    fs::write(
        dir.path().join("example.words/common.json"),
        r#"{"greeting": "hello"}"#,
    )
    .unwrap();
    let app = dir.path().join("example.app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join(PACKAGE_MANIFEST),
        "format=1\nschema=6\nid='example.app'\nversion='1.0.0'\ncapabilities=['template','script','resources']\n\
         [dependencies]\n'example.words'='1.0.0'\n\
         [script]\nreads=['pkg:example.words/common']\n\
         [data.hidden]\npath='hidden.txt'\nformat='text'\nformat_version=1\nsource='s'\nlicense='l'\n",
    )
    .unwrap();
    fs::create_dir_all(app.join("templates")).unwrap();
    fs::write(
        app.join("templates/app.vue"),
        "<script setup>\nimport { useData } from '@nanatype/vue';\nconst d = useData('pkg:example.words/common');\n</script>\n<template><Text id=\"t\">{{ d }}</Text></template>\n",
    )
    .unwrap();
    fs::write(app.join("hidden.txt"), "not granted").unwrap();
    let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    let snapshot =
        PackageProject::capture(&*registry.package_files("example.app").unwrap()).unwrap();
    let manifest = snapshot.manifest().unwrap();
    let access = DataAccess::for_plugin(&snapshot, &manifest).unwrap();
    let disclosed: Vec<_> = access.disclosures().collect();
    assert_eq!(
        disclosed.len(),
        1,
        "undeclared package data is not disclosed or readable"
    );
    assert_eq!(
        (
            disclosed[0].owner.as_str(),
            disclosed[0].source.as_str(),
            disclosed[0].protected
        ),
        ("example.words", "Word list", false)
    );
    let query = serde_json::json!({"kind": "pointer", "pointer": "/greeting"});
    let query_bytes = serde_json::to_vec(&query).unwrap();
    let answer_json = |r: &str, q: &serde_json::Value| -> Result<serde_json::Value, String> {
        let raw = access.answer_query(r, &serde_json::to_vec(q).unwrap())?;
        serde_json::from_slice(&raw).map_err(|e| e.to_string())
    };
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(
            &access
                .answer_query("pkg:example.words/common", &query_bytes)
                .unwrap()
        )
        .unwrap(),
        "hello"
    );
    fs::write(
        dir.path().join("example.words/common.json"),
        r#"{"greeting": "changed"}"#,
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(
            &access
                .answer_query("pkg:example.words/common", &query_bytes)
                .unwrap()
        )
        .unwrap(),
        "hello"
    );
    for (reference, query) in [
        ("hidden", serde_json::json!({"kind": "whole"})),
        ("common", serde_json::json!({"kind": "whole"})),
        (
            "pkg:example.words/common",
            serde_json::json!({"kind": "path", "path": "/etc/passwd"}),
        ),
        (
            "pkg:example.words/common",
            serde_json::json!({"kind": "whole", "url": "https://x"}),
        ),
        ("/etc/passwd", serde_json::json!({"kind": "whole"})),
    ] {
        assert!(
            answer_json(reference, &query).is_err(),
            "{reference} {query}"
        );
    }
}

#[test]
fn love_letter_declares_its_stroke_data_with_source_and_license_and_no_script() {
    let registry = SkinRegistry::new(None, "1.0.0");
    let files = registry.package_files("nanatype.love_letter").unwrap();
    let manifest = PackageManifest::read(&*files).unwrap();
    assert!(manifest.script.is_none());
    assert!(!manifest.capabilities.contains(&PackageCapability::Script));
    let (spec, path) = resolve_data(&*files, "strokes").unwrap();
    assert_eq!((spec.format, spec.format_version), (DataFormat::Nthz, 1));
    assert!(spec.source.contains("Make Me a Hanzi") && spec.license.contains("Arphic"));
    let data = load_data(&*files, &spec, &path, true).unwrap();
    assert!(matches!(&data.value, DataValue::Strokes(s) if s.len() == 6763));
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("letter.ntpkg");
    registry.export("nanatype.love_letter", &archive).unwrap();
    let exported = registry.inspect_package_archive(&archive).unwrap();
    for file in ["strokes.nthz", "ARPHICPL.TXT", "SOURCES.txt"] {
        assert!(exported.exists(file), "{file}");
    }
    assert!(resolve_data(&*exported, "strokes").is_ok());
}

#[test]
fn builtin_strokes_nthz_parses_validates_all_and_loads_glyphs() {
    let data = StrokeData::parse(STROKES).unwrap();
    assert_eq!(data.len(), 6763);
    assert!(data.contains('永'));
    assert!(!data.contains('?'));
    data.validate_all().unwrap();
    let glyph = data.glyph('永').unwrap();
    assert!(!glyph.strokes.is_empty());
    assert_eq!(glyph.strokes.len(), glyph.medians.len());
}

#[test]
fn all_28_builtin_skins_validate_kit_compatibility_and_overrides() {
    let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    let entries = registry.entries();
    assert_eq!(entries.len(), 28, "expected all 28 built-in skins");
    assert!(
        registry.template_packages().is_empty(),
        "skin-only overrides in night/parchment must not register as external template packages"
    );

    let builtins = builtin_templates();
    let specialized = [
        "nanatype.subtitle",
        "nanatype.adv",
        "nanatype.livechat",
        "nanatype.echo_void",
    ];

    for entry in entries {
        let loaded = registry
            .load(&entry.id)
            .unwrap_or_else(|e| panic!("failed to load {}: {e:?}", entry.id));
        let skin = &loaded.skin;
        assert_eq!(
            skin.meta.schema, SKIN_SCHEMA,
            "{}: must use schema = 6",
            entry.id
        );
        assert!(
            skin.has_explicit_design_system(),
            "{}: must declare explicit [design_system]",
            entry.id
        );
        assert!(
            skin.skin_kit.is_some(),
            "{}: missing explicit [skin.kit]",
            entry.id
        );

        if !specialized.contains(&entry.id.as_str()) {
            assert_eq!(
                skin.provided_components.len(),
                KitComponent::ALL.len(),
                "{}: general skin must support all 14 Skin Kit v1 components",
                entry.id
            );
            for (tmpl_id, spec) in builtins {
                let compat = check_skin_template_compat(skin, &spec.used_components);
                assert!(
                    compat.compatible,
                    "{} should be compatible with {tmpl_id}, got {:?}",
                    entry.id, compat.reasons
                );
            }
        }
    }

    let subtitle = registry.load("nanatype.subtitle").unwrap().skin;
    assert!(
        check_skin_template_compat(&subtitle, &builtins[TEMPLATE_DIALOGUE].used_components)
            .compatible
    );
    let sub_np =
        check_skin_template_compat(&subtitle, &builtins[TEMPLATE_NOW_PLAYING].used_components);
    assert!(!sub_np.compatible);
    assert!(!sub_np.missing_components.is_empty());

    let adv = registry.load("nanatype.adv").unwrap().skin;
    assert!(
        check_skin_template_compat(&adv, &builtins[TEMPLATE_DIALOGUE].used_components).compatible
    );
    assert!(!check_skin_template_compat(&adv, &builtins[TEMPLATE_VOTE].used_components).compatible);

    let livechat = registry.load("nanatype.livechat").unwrap().skin;
    assert!(
        check_skin_template_compat(&livechat, &builtins[TEMPLATE_DANMAKU].used_components)
            .compatible
    );
    assert!(
        check_skin_template_compat(&livechat, &builtins[TEMPLATE_HISTORY].used_components)
            .compatible
    );
    assert!(
        check_skin_template_compat(
            &livechat,
            &builtins[TEMPLATE_SUPERCHAT_BOARD].used_components
        )
        .compatible
    );
    assert!(builtins[TEMPLATE_DIALOGUE].used_components.is_empty());
    assert!(builtins[TEMPLATE_HISTORY].used_components.is_empty());
    assert!(!check_skin_template_compat(&livechat, &[KitComponent::NanaCanvas]).compatible);

    let echo_void = registry.load("nanatype.echo_void").unwrap().skin;
    assert!(
        check_skin_template_compat(&echo_void, &builtins[TEMPLATE_DIALOGUE].used_components)
            .compatible
    );
    assert!(
        !check_skin_template_compat(&echo_void, &builtins[TEMPLATE_TODO].used_components)
            .compatible
    );

    let night = registry.load("nanatype.night").unwrap().skin;
    let parchment = registry.load("nanatype.parchment").unwrap().skin;
    let celestial = registry.load("nanatype.celestial").unwrap().skin;
    assert!(
        night.provided_components[&KitComponent::NanaFrame]
            .surface
            .shape
            .shadows
            .iter()
            .any(|s| s.blur > 0.0 && !s.inset)
    );
    assert!(
        celestial.provided_components[&KitComponent::NanaFrame]
            .surface
            .shape
            .shadows
            .iter()
            .any(|s| s.inset && s.spread > 0.0)
    );

    for (id, skin) in [("night", &night), ("parchment", &parchment)] {
        let np = resolve_template(TEMPLATE_NOW_PLAYING, skin, None).unwrap();
        assert!(np.from_skin_override, "{id} should override now_playing");
        assert!(
            !np.spec.used_components.is_empty(),
            "{id} override should use Kit components"
        );
        validate_override_params(&builtins[TEMPLATE_NOW_PLAYING].params, &np.spec.params)
            .unwrap_or_else(|e| panic!("{id} override params invalid: {e:?}"));
        let compat = check_skin_template_compat(skin, &np.spec.used_components);
        assert!(
            compat.compatible,
            "{id} override compat failed: {:?}",
            compat.reasons
        );
    }
}

#[test]
fn example_scripted_vue_plugins_install_and_compile_cleanly() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");
    let dir = tempfile::tempdir().unwrap();
    let mut registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
    for name in ["counter-plugin", "phrase-plugin"] {
        registry
            .install(&examples.join(format!("{name}.ntpkg")))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }

    let counter_files = registry.package_files("example.counter").unwrap();
    let counter_bundle = load_templates_bundle(&*counter_files).unwrap();
    let counter_spec = counter_bundle
        .templates
        .get("example.counter/counter")
        .unwrap();
    assert!(
        counter_spec
            .used_components
            .contains(&KitComponent::NanaPanel)
    );
    assert!(
        counter_spec
            .used_components
            .contains(&KitComponent::NanaCanvas)
    );
    assert!(
        counter_spec
            .used_namespaces
            .contains(&BindingNamespace::State)
    );
    assert!(counter_spec.used_state_keys.contains(&"label".to_owned()));

    let phrase_files = registry.package_files("example.phrases").unwrap();
    let phrase_project = PackageProject::capture(&*phrase_files).unwrap();
    let phrase_manifest = phrase_project.manifest().unwrap();
    let data = DataAccess::for_plugin(&phrase_project, &phrase_manifest).unwrap();
    assert_eq!(data.disclosures().count(), 1);
    let phrase_bundle = load_templates_bundle(&*phrase_files).unwrap();
    let phrase_spec = phrase_bundle
        .templates
        .get("example.phrases/phrase")
        .unwrap();
    assert!(
        phrase_spec
            .used_components
            .contains(&KitComponent::NanaCard)
    );
    assert!(phrase_spec.used_state_keys.contains(&"phrase".to_owned()));
}
