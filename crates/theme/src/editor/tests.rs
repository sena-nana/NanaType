use super::*;
use crate::{DataFormat, DataSpec, PipelineSpec, SealIdentity};
use std::{collections::BTreeSet, path::Path};

fn registry(dir: &Path) -> SkinRegistry {
    SkinRegistry::new(Some(dir.join("installed")), "1.0.0")
}

#[test]
fn every_project_kind_starts_valid_and_round_trips_through_export_and_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = registry(dir.path());
    for kind in ProjectKind::ALL {
        let id = format!("editor.{}", kind.key());
        let mut project = template(kind, &id).unwrap();
        let manifest = project.manifest().unwrap();
        assert_eq!(ProjectKind::of(&manifest), kind);
        assert_eq!(manifest.capabilities, kind.capabilities());
        let (_, skin) = registry.inspect_project(&project).unwrap();
        assert_eq!(
            skin.is_some(),
            kind.capabilities().contains(&PackageCapability::Skin)
        );
        // Edit, export, install and open the installed copy again.
        let mut metadata = Metadata::of(&manifest);
        metadata.author = "作者".into();
        metadata.created_at = "2026-10-19".into();
        metadata.licensed_to = "所有观众".into();
        metadata.license = "MIT".into();
        apply_metadata(&mut project, &metadata).unwrap();
        let archive = dir.path().join(format!("{id}.ntpkg"));
        project.export(&archive).unwrap();
        registry.install(&archive).unwrap();
        let reopened = PackageProject::capture(&*registry.package_files(&id).unwrap()).unwrap();
        assert_eq!(reopened.files, project.files, "{id}");
        assert_eq!(Metadata::of(&reopened.manifest().unwrap()), metadata);
        assert_eq!(read_archive(&archive).unwrap().files, project.files);
    }
}

#[test]
fn metadata_edits_keep_comments_and_add_starter_content() {
    let mut project = template(ProjectKind::Resources, "editor.meta").unwrap();
    let mut text = String::from_utf8(project.files[PACKAGE_MANIFEST].clone()).unwrap();
    text.insert_str(0, "# keep me\n");
    project.set(PACKAGE_MANIFEST, text.into_bytes()).unwrap();
    let mut metadata = Metadata::of(&project.manifest().unwrap());
    metadata.capabilities = ProjectKind::Mixed.capabilities();
    apply_metadata(&mut project, &metadata).unwrap();
    let text = String::from_utf8(project.files[PACKAGE_MANIFEST].clone()).unwrap();
    assert!(text.starts_with("# keep me\n"), "{text}");
    assert!(project.files.contains_key("main.lua"));
    assert!(project.files.contains_key(MANIFEST));
    assert_eq!(project.manifest().unwrap().entry(), Some("main.lua"));
    // A bad value leaves the project unchanged.
    let before = project.files.clone();
    metadata.created_at = "2026-02-30".into();
    assert!(apply_metadata(&mut project, &metadata).is_err());
    assert_eq!(project.files, before);
    // Turning Lua off removes its grant; the source file stays for review.
    metadata.created_at.clear();
    metadata.capabilities = vec![PackageCapability::Skin, PackageCapability::Resources];
    apply_metadata(&mut project, &metadata).unwrap();
    assert!(project.manifest().unwrap().lua.is_none());
}

#[test]
fn imports_check_names_sizes_and_that_content_matches_the_extension() {
    let mut project = template(ProjectKind::Skin, "editor.import").unwrap();
    let png = {
        let mut out = Vec::new();
        image::RgbaImage::new(2, 3)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    };
    let path = import_asset(&mut project, "images", "../../evil/a.png", png.clone()).unwrap();
    assert_eq!(path, "images/a.png", "only the file name is kept");
    let info = inventory(&project)
        .into_iter()
        .find(|f| f.path == path)
        .unwrap();
    assert_eq!(
        (info.kind, info.format.as_str()),
        (AssetKind::Image, "PNG 2×3")
    );
    assert!(!info.editable, "binary files are shown, not edited as text");
    assert!(
        import_asset(&mut project, "images", "a.png", png.clone()).is_err(),
        "no overwrite"
    );
    assert!(import_asset(&mut project, "", "fake.png", b"not an image".to_vec()).is_err());
    assert!(import_asset(&mut project, "", "image.lua", png.clone()).is_err());
    assert!(import_asset(&mut project, "", "tool.exe", b"MZ".to_vec()).is_err());
    assert!(import_asset(&mut project, "", "package.toml", b"x=1".to_vec()).is_err());
    assert!(import_asset(&mut project, "dependencies/x", "a.txt", b"x".to_vec()).is_err());
    assert!(import_asset(&mut project, "C:", "a.txt", b"x".to_vec()).is_err());
    let huge = vec![b'a'; crate::MAX_FILE_BYTES as usize + 1];
    assert!(import_asset(&mut project, "", "big.txt", huge).is_err());
    import_asset(&mut project, "data", "words.json", b"{\"a\":1}".to_vec()).unwrap();
}

#[test]
fn signed_projects_keep_protected_files_read_only_and_report_truthfully() {
    let mut project = template(ProjectKind::Mixed, "editor.signed").unwrap();
    let key = SealIdentity::generate().unwrap();
    project
        .seal(&key, &BTreeSet::from(["main.lua".into()]))
        .unwrap();
    let files = inventory(&project);
    let row = |path: &str| files.iter().find(|f| f.path == path).unwrap().clone();
    assert!(row(PACKAGE_MANIFEST).protected && !row(PACKAGE_MANIFEST).editable);
    assert!(row("main.lua").protected && !row("main.lua").editable);
    assert!(row(MANIFEST).editable && !row(MANIFEST).protected);
    assert!(project.set("main.lua", b"return {}".to_vec()).is_err());
    let metadata = Metadata::of(&project.manifest().unwrap());
    assert!(apply_metadata(&mut project, &metadata).is_err());
    assert!(
        remove_file(&mut project, MANIFEST).is_err(),
        "inventory is signed"
    );
    // Editable files change; the seal still verifies, honestly.
    project
        .set(MANIFEST, b"[chrome]\naccent = \"#000000\"\n".to_vec())
        .unwrap();
    assert!(verify_integrity(&project).unwrap().is_some());
    // A tampered snapshot makes every local file read-only.
    let mut tampered = project.clone();
    tampered.files.insert("main.lua".into(), b"x".to_vec());
    assert!(inventory(&tampered).iter().all(|f| !f.editable));
    // A derived copy drops the seal, records its source and is editable.
    let mut copy = derive_copy(&project, "editor.signed-copy").unwrap();
    assert!(!copy.files.contains_key(INTEGRITY_FILE));
    let manifest = copy.manifest().unwrap();
    assert_eq!(manifest.derived_from, "editor.signed@1.0.0");
    assert_eq!(manifest.meta.id, "editor.signed-copy");
    copy.set("main.lua", b"return {}".to_vec()).unwrap();
    assert!(derive_copy(&project, "editor.signed").is_err());
    // The owner may unseal and sign again.
    project.files.remove(INTEGRITY_FILE);
    project.set("main.lua", b"return {}".to_vec()).unwrap();
    project.seal(&key, &BTreeSet::new()).unwrap();
}

#[test]
fn formatting_keeps_comments_order_and_meaning() {
    let toml = "# head\n  a=1   # one\nb   =  \"x\"  \n\n[t]\n    c=[1,2]\n";
    let formatted = format_toml(toml).unwrap();
    assert_eq!(
        formatted,
        "# head\na = 1 # one\nb = \"x\"\n\n[t]\nc = [1,2]\n"
    );
    assert_eq!(format_toml(&formatted).unwrap(), formatted);
    assert!(format_toml("a = ").is_err());
    let json = r#"{"z":[1,{"y":"a,b"}],"a":{} ,"e":[]}"#;
    let formatted = format_json(json).unwrap();
    assert_eq!(
        formatted,
        "{\n  \"z\": [\n    1,\n    {\n      \"y\": \"a,b\"\n    }\n  ],\n  \"a\": {},\n  \"e\": []\n}\n"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&formatted).unwrap(),
        serde_json::from_str::<serde_json::Value>(json).unwrap()
    );
    assert!(format_json("{").is_err());
}

#[test]
fn diagnostics_point_at_the_line_and_key() {
    let bad = "a = 1\nb = \n";
    let d = check_source("skin.toml", bad, None);
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].line, d[0].level), (2, Level::Error));
    for (path, format) in [
        ("data/x.json", None),
        ("data/x.txt", Some(DataFormat::Json)),
    ] {
        let d = check_source(path, "{\n  \"a\": 1,\n}", format);
        assert_eq!((d[0].path.as_str(), d[0].line), (path, 3));
    }
    assert!(check_source("data/x.json", "not JSON", Some(DataFormat::Text)).is_empty());
    let manifest = "format = 1\nschema = 3\nid = \"a.b\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\nauthr = \"x\"\n";
    let d = check_source(PACKAGE_MANIFEST, manifest, None);
    assert_eq!((d[0].line, d[0].column), (6, 1), "{d:?}");
    assert_eq!(line_column("一\n二三", "一\n二".len()), (2, 2));
    // Validation results, warnings included, are placed on their key.
    let mut project = template(ProjectKind::Skin, "editor.diag").unwrap();
    project
        .set(
            MANIFEST,
            b"[chrome]\naccent = \"#123456\"\n\n[dialogue]\nfont_size = -4\n".to_vec(),
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let (_, skin) = registry.inspect_project(&project).unwrap();
    let located = locate(&project, &skin.unwrap().warnings[0]);
    assert_eq!(
        (located.path.as_str(), located.line),
        (MANIFEST, 5),
        "{located:?}"
    );
    assert_eq!(located.level, Level::Warning);
    project
        .set(
            MANIFEST,
            b"[chrome]\naccent = \"#123456\"\n\n[dialogue.text]\nsize = \"big\"\n".to_vec(),
        )
        .unwrap();
    let errors = registry.inspect_project(&project).unwrap_err();
    let located = locate(&project, &errors[0]);
    assert_eq!(located.path, MANIFEST);
    assert!(located.line >= 4, "{located:?} from {errors:?}");
}

#[test]
fn dependencies_are_bundled_from_the_registry_and_follow_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let mut project = template(ProjectKind::Skin, "editor.child").unwrap();
    let mut metadata = Metadata::of(&project.manifest().unwrap());
    let base = registry.package_files(crate::DEFAULT_SKIN).unwrap();
    let version = PackageManifest::read(&*base).unwrap().meta.version;
    metadata
        .dependencies
        .insert(crate::DEFAULT_SKIN.into(), version);
    apply_metadata(&mut project, &metadata).unwrap();
    bundle_dependencies(&mut project, &registry).unwrap();
    let prefix = format!("dependencies/{}/", crate::DEFAULT_SKIN);
    assert!(project.files.keys().any(|p| p.starts_with(&prefix)));
    assert!(
        inventory(&project)
            .iter()
            .filter(|f| f.path.starts_with(&prefix))
            .all(|f| !f.editable && f.dependency.as_deref() == Some(crate::DEFAULT_SKIN))
    );
    registry.inspect_project(&project).unwrap();
    metadata.dependencies.clear();
    apply_metadata(&mut project, &metadata).unwrap();
    bundle_dependencies(&mut project, &registry).unwrap();
    assert!(!project.files.keys().any(|p| p.starts_with("dependencies/")));
}

#[test]
fn drafts_save_list_load_and_discard_without_validation() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = template(ProjectKind::Lua, "editor.draft").unwrap();
    project.set("main.lua", b"unfinished(".to_vec()).unwrap();
    project.set(PACKAGE_MANIFEST, b"broken =".to_vec()).unwrap();
    let info = DraftInfo {
        id: "d1".into(),
        package: "editor.draft".into(),
        origin: DraftOrigin::Copy {
            from: "a@1.0.0".into(),
        },
        saved_at: 7,
    };
    save_draft(dir.path(), &info, &project).unwrap();
    assert_eq!(list_drafts(dir.path()), vec![info.clone()]);
    let (loaded, files) = load_draft(dir.path(), "d1").unwrap();
    assert_eq!((loaded, files.files), (info, project.files));
    assert!(load_draft(dir.path(), "../d1").is_err());
    discard_draft(dir.path(), "d1").unwrap();
    assert!(list_drafts(dir.path()).is_empty());
}

#[test]
fn builtin_packages_open_as_projects_and_copy_into_valid_derived_packages() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let project =
        PackageProject::capture(&*registry.package_files("nanatype.love_letter").unwrap()).unwrap();
    let files = inventory(&project);
    let strokes = files.iter().find(|f| f.path == "strokes.nthz").unwrap();
    assert_eq!(strokes.kind, AssetKind::Data(DataFormat::Nthz));
    assert!(strokes.data.as_ref().unwrap().1.license.contains("Arphic"));
    assert!(pipelines(&project).iter().any(|(name, p)| {
        name == "stroke_map"
            && p.as_ref()
                .is_ok_and(|p| p.processor == "text.stroke_time_map" && p.version == 1)
    }));
    let copy = derive_copy(&project, "my.love-letter").unwrap();
    registry.inspect_project(&copy).unwrap();
}

fn spec(path: &str, format: DataFormat) -> DataSpec {
    DataSpec {
        path: path.into(),
        format,
        format_version: 1,
        source: "original work".into(),
        license: "CC0-1.0".into(),
        constraints: None,
    }
}

#[test]
fn data_forms_edit_rename_and_remove_declarations_in_place() {
    let mut project = template(ProjectKind::Mixed, "editor.data").unwrap();
    let text = String::from_utf8(project.files[PACKAGE_MANIFEST].clone()).unwrap();
    let text = text
        .replace("[data.notes]", "# the notes\n[data.notes]")
        .replace("format = \"text\"", "format = \"text\" # never guessed");
    project.set(PACKAGE_MANIFEST, text.into_bytes()).unwrap();
    project
        .set("data/words.json", b"{\"words\": [1, 2]}".to_vec())
        .unwrap();
    // Add a JSON declaration with constraints.
    let mut words = spec("data/words.json", DataFormat::Json);
    words.constraints = Some(crate::JsonConstraints {
        root: Some(crate::JsonType::Object),
        required: vec!["words".into()],
        number_range: Some([0.0, 2.5]),
        ..Default::default()
    });
    apply_data(&mut project, None, Some(("words", &words))).unwrap();
    let manifest = project.manifest().unwrap();
    assert_eq!(manifest.data["words"], words);
    // Rename and edit the text declaration: comments stay, reads follow.
    let mut notes = spec("data/notes.txt", DataFormat::Text);
    notes.license = "MIT".into();
    apply_data(&mut project, Some("notes"), Some(("lines", &notes))).unwrap();
    let text = String::from_utf8(project.files[PACKAGE_MANIFEST].clone()).unwrap();
    assert!(text.contains("# the notes\n[data.lines]"), "{text}");
    assert!(text.contains("format = \"text\" # never guessed"), "{text}");
    let manifest = project.manifest().unwrap();
    assert_eq!(manifest.data["lines"], notes);
    assert!(!manifest.data.contains_key("notes"));
    assert_eq!(manifest.lua.unwrap().reads, vec!["lines".to_owned()]);
    let dir = tempfile::tempdir().unwrap();
    registry(dir.path()).inspect_project(&project).unwrap();
    // Invalid edits leave the project unchanged.
    let before = project.files.clone();
    let rejected = [
        (
            None,
            Some(("words", spec("data/words.json", DataFormat::Json))),
        ),
        (
            None,
            Some(("Bad ID", spec("data/words.json", DataFormat::Json))),
        ),
        (
            None,
            Some(("missing", spec("data/missing.txt", DataFormat::Text))),
        ),
        (
            None,
            Some(("pkg", spec(PACKAGE_MANIFEST, DataFormat::Text))),
        ),
        (
            Some("lines"),
            Some(("lines", spec("data/notes.txt", DataFormat::Text))),
        ),
        (
            None,
            Some((
                "v2",
                DataSpec {
                    format_version: 2,
                    ..notes.clone()
                },
            )),
        ),
        (
            None,
            Some((
                "nosrc",
                DataSpec {
                    source: " ".into(),
                    ..notes.clone()
                },
            )),
        ),
        (
            None,
            Some((
                "textc",
                DataSpec {
                    constraints: words.constraints.clone(),
                    ..notes.clone()
                },
            )),
        ),
        // Still read by the script.
        (Some("lines"), None),
        (Some("absent"), None),
    ];
    for (i, (previous, entry)) in rejected.iter().enumerate() {
        let entry = entry.as_ref().map(|(id, s)| (*id, s));
        if i == 4 {
            // Renaming onto an existing ID is refused.
            assert!(apply_data(&mut project, Some("words"), entry).is_err());
            assert_eq!(project.files, before);
            continue;
        }
        assert!(apply_data(&mut project, *previous, entry).is_err(), "{i}");
        assert_eq!(project.files, before, "{i}");
    }
    // Removing an unread declaration works; the last one drops the table.
    apply_data(&mut project, Some("words"), None).unwrap();
    let manifest = project.manifest().unwrap();
    assert_eq!(manifest.data.keys().collect::<Vec<_>>(), ["lines"]);
    // Signed manifests are read-only.
    let key = SealIdentity::generate().unwrap();
    project.seal(&key, &BTreeSet::new()).unwrap();
    let before = project.files.clone();
    assert!(apply_data(&mut project, None, Some(("more", &notes))).is_err());
    assert_eq!(project.files, before);
}

#[test]
fn pipeline_forms_write_valid_declarations_and_refuse_new_errors() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let mut project =
        PackageProject::capture(&*registry.package_files("nanatype.love_letter").unwrap()).unwrap();
    project.files.remove(INTEGRITY_FILE);
    let skin = String::from_utf8(project.files[MANIFEST].clone()).unwrap();
    let skin = skin.replace(
        "[pipelines.stroke_map]",
        "# stroke timing\n[pipelines.stroke_map]",
    );
    project.set(MANIFEST, skin.into_bytes()).unwrap();
    let (_, original) = pipelines(&project).remove(0);
    let original = original.unwrap();
    // A second, unused pipeline is allowed (validation warns about it).
    apply_pipeline(&mut project, None, Some(("spare", &original))).unwrap();
    assert_eq!(pipelines(&project).len(), 2);
    registry.inspect_project(&project).unwrap();
    // Editing in place keeps the comment and the material binding.
    apply_pipeline(
        &mut project,
        Some("stroke_map"),
        Some(("stroke_map", &original)),
    )
    .unwrap();
    let text = String::from_utf8(project.files[MANIFEST].clone()).unwrap();
    assert!(
        text.contains("# stroke timing\n[pipelines.stroke_map]"),
        "{text}"
    );
    assert!(
        text.contains("inputs = { strokes = { data = \"strokes\" } }"),
        "{text}"
    );
    // Refused: unknown processor, missing input, undeclared or mistyped data,
    // a pipeline input that is not a texture-compatible port, a cycle, and
    // removing the pipeline a material reads.
    let before = project.files.clone();
    let with = |f: &dyn Fn(&mut PipelineSpec)| {
        let mut p = original.clone();
        f(&mut p);
        p
    };
    let cases = [
        (Some("spare"), Some(("spare", with(&|p| p.version = 9)))),
        (Some("spare"), Some(("spare", with(&|p| p.inputs.clear())))),
        (
            Some("spare"),
            Some((
                "spare",
                with(&|p| {
                    p.inputs.get_mut("strokes").unwrap().data = Some("nothing".into());
                }),
            )),
        ),
        (
            Some("spare"),
            Some((
                "spare",
                with(&|p| {
                    p.inputs.insert(
                        "strokes".into(),
                        crate::PortSource {
                            pipeline: Some("stroke_map".into()),
                            output: Some("time".into()),
                            data: None,
                        },
                    );
                }),
            )),
        ),
        (
            Some("spare"),
            Some((
                "spare",
                with(&|p| {
                    p.params.insert("speed".into(), 1.0);
                }),
            )),
        ),
        (None, Some(("stroke_map", original.clone()))),
        (None, Some(("bad name", original.clone()))),
        (Some("stroke_map"), None),
    ];
    for (i, (previous, entry)) in cases.iter().enumerate() {
        let entry = entry.as_ref().map(|(n, s)| (*n, s));
        assert!(
            apply_pipeline(&mut project, *previous, entry).is_err(),
            "{i}"
        );
        assert_eq!(project.files, before, "{i}");
    }
    // Renaming and removing an unused pipeline.
    apply_pipeline(&mut project, Some("spare"), Some(("extra", &original))).unwrap();
    apply_pipeline(&mut project, Some("extra"), None).unwrap();
    assert_eq!(pipelines(&project).len(), 1);
    registry.inspect_project(&project).unwrap();
    // A malformed declaration is reported, not hidden.
    let skin = String::from_utf8(project.files[MANIFEST].clone()).unwrap()
        + "\n[pipelines.broken]\nprocessor = 3\n";
    project.set(MANIFEST, skin.into_bytes()).unwrap();
    assert!(
        pipelines(&project)
            .iter()
            .any(|(n, p)| n == "broken" && p.is_err())
    );
    // A signed skin is read-only.
    let mut sealed = template(ProjectKind::Skin, "editor.sealed-pipes").unwrap();
    let key = SealIdentity::generate().unwrap();
    sealed
        .seal(&key, &BTreeSet::from([MANIFEST.to_owned()]))
        .unwrap();
    assert!(apply_pipeline(&mut sealed, None, Some(("p", &original))).is_err());
}

#[test]
fn table_range_tracks_nested_tables_arrays_and_strings_accurately() {
    let path = |s: &str| s.split('.').map(str::to_owned).collect::<Vec<_>>();
    let text = "\
id = 1
[dialogue]
x = 1
[dialogue.nameplate] # tag
size = 2
[dialogue.nameplate.shadow]
blur = 1
[dialogue.portrait]
size = 3
";
    let range = table_range(text, &path("dialogue.nameplate")).unwrap();
    assert_eq!(
        &text[range.0..range.1],
        "[dialogue.nameplate] # tag\nsize = 2\n[dialogue.nameplate.shadow]\nblur = 1\n"
    );
    let range = table_range(text, &path("dialogue.portrait")).unwrap();
    assert_eq!(&text[range.0..range.1], "[dialogue.portrait]\nsize = 3\n");
    assert!(table_range(text, &path("dialogue.text")).is_none());

    let decor = "\
[[dialogue.decor]]
text = 'a'
[[dialogue.decor]]
text = 'b'
[chrome]
";
    let range = table_range(decor, &path("dialogue.decor.0")).unwrap();
    assert_eq!(&decor[range.0..range.1], "[[dialogue.decor]]\ntext = 'a'\n");
    let range = table_range(decor, &path("dialogue.decor.1")).unwrap();
    assert_eq!(&decor[range.0..range.1], "[[dialogue.decor]]\ntext = 'b'\n");

    let tricky = "\
[dialogue.nameplate]
label = \"# not a comment\"
code = \"\"\"
[dialogue.portrait]
fake = 1
\"\"\"
[dialogue.portrait]
size = 4
";
    let range = table_range(tricky, &path("dialogue.nameplate")).unwrap();
    assert_eq!(
        &tricky[range.0..range.1],
        "[dialogue.nameplate]\nlabel = \"# not a comment\"\ncode = \"\"\"\n[dialogue.portrait]\nfake = 1\n\"\"\"\n"
    );
}

#[test]
fn decor_list_operations_add_duplicate_reorder_and_remove() {
    let mut project = template(ProjectKind::Skin, "editor.decor-ops").unwrap();
    let target = vec!["dialogue".to_owned()];

    assert!(apply_decor_list(&mut project, &target, None, [800., 240.], DecorListOp::Add).unwrap());
    assert!(
        apply_decor_list(
            &mut project,
            &target,
            None,
            [800., 240.],
            DecorListOp::Duplicate(0)
        )
        .unwrap()
    );
    let doc = parse_document(project.text(MANIFEST).unwrap()).unwrap();
    let arr = value_at(&doc, &["dialogue".into(), "decor".into()])
        .and_then(PropertyValue::as_array)
        .unwrap();
    assert_eq!(arr.len(), 2);

    // Mutate item 1 so MoveDown/MoveUp order is observable.
    set_declaration(
        &mut project,
        MANIFEST,
        &[
            "dialogue".into(),
            "decor".into(),
            "1".into(),
            "radius".into(),
        ],
        Some("16"),
        None,
        true,
    )
    .unwrap();
    assert!(
        apply_decor_list(
            &mut project,
            &target,
            None,
            [800., 240.],
            DecorListOp::MoveUp(0)
        )
        .unwrap()
    );
    let doc = parse_document(project.text(MANIFEST).unwrap()).unwrap();
    assert_eq!(
        value_at(
            &doc,
            &[
                "dialogue".into(),
                "decor".into(),
                "0".into(),
                "radius".into(),
            ]
        )
        .and_then(PropertyValue::as_integer),
        Some(16)
    );

    assert!(
        !apply_decor_list(
            &mut project,
            &target,
            None,
            [800., 240.],
            DecorListOp::Remove(99)
        )
        .unwrap()
    );
    assert!(
        apply_decor_list(
            &mut project,
            &target,
            None,
            [800., 240.],
            DecorListOp::Remove(0)
        )
        .unwrap()
    );
    let doc = parse_document(project.text(MANIFEST).unwrap()).unwrap();
    let arr = value_at(&doc, &["dialogue".into(), "decor".into()])
        .and_then(PropertyValue::as_array)
        .unwrap();
    assert_eq!(arr.len(), 1);
}

#[test]
fn decor_presets_and_layers_preserve_comments_and_validate() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let mut project = template(ProjectKind::Skin, "editor.decor-presets").unwrap();
    let png = {
        let mut out = Vec::new();
        image::RgbaImage::new(4, 4)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    };
    let img_path = import_asset(&mut project, "images", "orb.png", png).unwrap();
    let target = vec!["dialogue".to_owned()];

    let i0 = add_decor_preset(
        &mut project,
        &target,
        None,
        [760., 180.],
        DecorPresetKind::Image {
            path: img_path,
            size: [32., 32.],
        },
    )
    .unwrap();
    let i1 = add_decor_preset(
        &mut project,
        &target,
        None,
        [760., 180.],
        DecorPresetKind::Motif {
            motif: crate::MotifPreset::Blossom,
        },
    )
    .unwrap();
    let i2 = add_decor_preset(
        &mut project,
        &target,
        None,
        [760., 180.],
        DecorPresetKind::Text {
            text: "✦".into(),
        },
    )
    .unwrap();
    let i3 = add_decor_preset(
        &mut project,
        &target,
        None,
        [760., 180.],
        DecorPresetKind::Shape,
    )
    .unwrap();
    assert_eq!((i0, i1, i2, i3), (0, 1, 2, 3));

    let (_, loaded) = registry.inspect_project(&project).unwrap();
    let skin = loaded.unwrap();
    assert!(skin.warnings.is_empty(), "{:?}", skin.warnings);
    assert_eq!(skin.skin.dialogue.decor.len(), 4);
    assert_eq!(skin.skin.dialogue.decor[1].motif, Some(crate::MotifPreset::Blossom));
    assert_eq!(skin.skin.dialogue.decor[2].text, "✦");

    // Comment-preserving layer update on [[dialogue.decor]]
    project
        .set(
            MANIFEST,
            b"# decor header\n[[dialogue.decor]]\n# keep comment\nsize = [32, 32]\ncolor = \"#85a8ff\"\n"
                .to_vec(),
        )
        .unwrap();
    assert!(
        set_decor_layer(
            &mut project,
            &target,
            0,
            crate::DecorLayer::Below,
            None,
            [760., 180.]
        )
        .unwrap()
    );
    assert!(
        !set_decor_layer(
            &mut project,
            &target,
            9,
            crate::DecorLayer::Below,
            None,
            [760., 180.]
        )
        .unwrap()
    );
    let skin_text = project.text(MANIFEST).unwrap();
    assert!(skin_text.contains("# keep comment\n"), "{skin_text}");
    let (_, loaded) = registry.inspect_project(&project).unwrap();
    assert_eq!(loaded.unwrap().skin.dialogue.decor[0].layer, crate::DecorLayer::Below);

    // Reject bad preset arguments without mutating project.
    let before = project.files.clone();
    assert!(
        add_decor_preset(
            &mut project,
            &target,
            None,
            [760., 180.],
            DecorPresetKind::Image {
                path: "../evil.png".into(),
                size: [16., 16.]
            }
        )
        .is_err()
    );
    assert!(
        add_decor_preset(
            &mut project,
            &target,
            None,
            [760., 180.],
            DecorPresetKind::Text {
                text: "123456789".into()
            }
        )
        .is_err()
    );
    assert_eq!(project.files, before);
}

#[test]
fn set_base_with_dependency_syncs_and_prunes_orphaned_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let mut project = template(ProjectKind::Skin, "editor.child-base").unwrap();
    let manifest_with_comment = format!(
        "# top comment\n{}",
        project.text(PACKAGE_MANIFEST).unwrap()
    );
    project
        .set(PACKAGE_MANIFEST, manifest_with_comment.into_bytes())
        .unwrap();

    set_base_with_dependency(&mut project, &registry, Some("nanatype.halo")).unwrap();
    let text = project.text(PACKAGE_MANIFEST).unwrap();
    assert!(text.starts_with("# top comment\n"), "{text}");
    let m = project.manifest().unwrap();
    let halo_ver = PackageManifest::read(&*registry.package_files("nanatype.halo").unwrap())
        .unwrap()
        .meta
        .version;
    assert_eq!(m.meta.base.as_deref(), Some("nanatype.halo"));
    assert_eq!(m.dependencies.get("nanatype.halo"), Some(&halo_ver));

    // Switch base: orphaned nanatype.halo is removed.
    set_base_with_dependency(&mut project, &registry, Some("nanatype.sakura")).unwrap();
    let m = project.manifest().unwrap();
    assert_eq!(m.meta.base.as_deref(), Some("nanatype.sakura"));
    assert!(!m.dependencies.contains_key("nanatype.halo"));
    assert!(m.dependencies.contains_key("nanatype.sakura"));

    // If skin.toml references pkg:nanatype.sakura/..., switching away keeps nanatype.sakura in [dependencies].
    project
        .set(
            MANIFEST,
            b"[dialogue]\nbackground = \"pkg:nanatype.sakura/still.png\"\n".to_vec(),
        )
        .unwrap();
    set_base_with_dependency(&mut project, &registry, Some("nanatype.halo")).unwrap();
    let m = project.manifest().unwrap();
    assert_eq!(m.meta.base.as_deref(), Some("nanatype.halo"));
    assert!(m.dependencies.contains_key("nanatype.sakura"));
    assert!(m.dependencies.contains_key("nanatype.halo"));

    // Remove the pkg: reference and clear base -> both dependencies are gone.
    project
        .set(MANIFEST, b"[chrome]\naccent = \"#7c6cf0\"\n".to_vec())
        .unwrap();
    set_base_with_dependency(&mut project, &registry, Some("nanatype.sakura")).unwrap();
    set_base_with_dependency(&mut project, &registry, None).unwrap();
    let m = project.manifest().unwrap();
    assert!(m.meta.base.is_none());
    assert!(m.dependencies.is_empty());

    // Invalid base leaves project unchanged.
    let before = project.files.clone();
    assert!(set_base_with_dependency(&mut project, &registry, Some("missing.skin")).is_err());
    assert!(set_base_with_dependency(&mut project, &registry, Some("editor.child-base")).is_err());
    assert!(set_base_with_dependency(&mut project, &registry, Some("Bad ID")).is_err());
    assert_eq!(project.files, before);
}

#[test]
fn wizard_templates_id_generation_and_create_skin_project_modes() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = registry(dir.path());
    assert_eq!(CURATED_SKIN_TEMPLATES.len(), 8);
    for id in CURATED_SKIN_TEMPLATES {
        assert!(registry.entry(id).is_some(), "missing curated template {id}");
    }

    for (name, author) in [
        ("My Cool Skin", "Alice"),
        ("樱花之梦", "小明"),
        ("", ""),
        ("Very Long Skin Name That Exceeds Sixty Four Characters Easily When Repeated", "AuthorWithLongHandleName"),
        ("Skin", "CON"),
        ("Test", "NUL"),
    ] {
        let id = generate_package_id(name, author);
        assert!(id.len() <= 64, "{id}");
        assert!(crate::package::valid_id(&id), "invalid generated id: {id}");
    }
    assert_ne!(
        generate_package_id("樱花", "小明"),
        generate_package_id("夜空", "小明")
    );

    // 1. Blank mode produces a visible box & text with zero warnings.
    let blank = create_skin_project(
        &registry,
        SkinStart::Blank,
        "Blank Test",
        "Tester",
        "MIT",
        None,
    )
    .unwrap();
    let (_, loaded) = registry.inspect_project(&blank).unwrap();
    let loaded = loaded.unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert!(loaded.skin.dialogue.box_.color.a > 0);
    assert!(loaded.skin.dialogue.box_.radius > 0.0);
    assert!(loaded.skin.dialogue.box_.border_width > 0.0);
    assert!(loaded.skin.dialogue.text.color.a > 0);

    // 2. Inherit mode sets base + exact dependency and preserves base accent.
    let inherited = create_skin_project(
        &registry,
        SkinStart::Inherit {
            base_id: "nanatype.sakura".into(),
        },
        "Sakura Remix",
        "Alice",
        "MIT",
        Some("alice.sakura-remix"),
    )
    .unwrap();
    let m = inherited.manifest().unwrap();
    assert_eq!(m.meta.id, "alice.sakura-remix");
    assert_eq!(m.meta.base.as_deref(), Some("nanatype.sakura"));
    assert!(m.dependencies.contains_key("nanatype.sakura"));
    let (_, loaded_inh) = registry.inspect_project(&inherited).unwrap();
    assert_eq!(
        loaded_inh.unwrap().skin.chrome.accent,
        registry.load("nanatype.sakura").unwrap().skin.chrome.accent
    );

    // 3. Copy mode produces a standalone package with no base or dependency.
    let copied = create_skin_project(
        &registry,
        SkinStart::Copy {
            base_id: "nanatype.halo".into(),
        },
        "Halo Copy",
        "Bob",
        "CC0-1.0",
        None,
    )
    .unwrap();
    let m = copied.manifest().unwrap();
    assert_eq!(m.meta.id, "bob.halo-copy");
    assert!(m.meta.base.is_none());
    assert!(m.dependencies.is_empty());
    assert!(!copied.files.contains_key(INTEGRITY_FILE));
    assert!(copied.files.contains_key("still.png"));

    // 4. Copy of a skin that itself inherits from a base flattens cleanly without base dependency.
    let archive = dir.path().join("inherited.ntpkg");
    inherited.export(&archive).unwrap();
    registry.install(&archive).unwrap();
    let flattened = create_skin_project(
        &registry,
        SkinStart::Copy {
            base_id: "alice.sakura-remix".into(),
        },
        "Flattened Sakura",
        "Carol",
        "MIT",
        None,
    )
    .unwrap();
    let fm = flattened.manifest().unwrap();
    assert!(fm.meta.base.is_none());
    assert!(fm.dependencies.is_empty());
    registry.inspect_project(&flattened).unwrap();
}

#[test]
fn anchor_offset_preserve_position_keeps_visual_coordinates_across_all_anchors() {
    let anchors = [
        crate::Anchor::TopLeft,
        crate::Anchor::Top,
        crate::Anchor::TopRight,
        crate::Anchor::Left,
        crate::Anchor::Center,
        crate::Anchor::Right,
        crate::Anchor::BottomLeft,
        crate::Anchor::Bottom,
        crate::Anchor::BottomRight,
    ];
    let box_size = [760.0_f32, 200.0_f32];
    let elem_size = [120.0_f32, 44.0_f32];
    let initial_offset = [34.5_f32, -12.25_f32];

    let resolve_top_left = |anchor: crate::Anchor, offset: [f32; 2]| -> [f32; 2] {
        let p = crate::place(
            anchor,
            offset,
            [crate::Len::Px(elem_size[0]), crate::Len::Px(elem_size[1])],
        );
        [
            p.left.percent / 100.0 * box_size[0] + p.left.px,
            p.top.percent / 100.0 * box_size[1] + p.top.px,
        ]
    };

    let expected = resolve_top_left(crate::Anchor::TopLeft, initial_offset);
    for &to in &anchors {
        let shifted = anchor_offset_preserve_position(
            crate::Anchor::TopLeft,
            to,
            initial_offset,
            box_size,
            elem_size,
        );
        let actual = resolve_top_left(to, shifted);
        assert!(
            (actual[0] - expected[0]).abs() < 1e-3 && (actual[1] - expected[1]).abs() < 1e-3,
            "anchor {to:?}: expected {expected:?}, got {actual:?}"
        );
        let back = anchor_offset_preserve_position(
            to,
            crate::Anchor::TopLeft,
            shifted,
            box_size,
            elem_size,
        );
        assert!(
            (back[0] - initial_offset[0]).abs() < 1e-3
                && (back[1] - initial_offset[1]).abs() < 1e-3
        );
    }
}

#[test]
fn curated_wgsl_presets_pass_sandbox_and_apply_without_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    assert!(!PRESET_EFFECTS.is_empty());
    assert!(!PRESET_MATERIALS.is_empty());

    for preset in PRESET_EFFECTS {
        crate::validate_shader(preset.wgsl)
            .unwrap_or_else(|e| panic!("effect `{}` failed validation: {e}", preset.id));
        let mut project = template(ProjectKind::Skin, "editor.fx-test").unwrap();
        project
            .set(
                MANIFEST,
                b"# keep comment\n[chrome]\naccent = \"#7c6cf0\"\n".to_vec(),
            )
            .unwrap();
        apply_preset_effect(&mut project, preset.id, preset.default_target).unwrap();
        // Idempotent second call does not duplicate [[dialogue.shader_effects]].
        apply_preset_effect(&mut project, preset.id, preset.default_target).unwrap();
        assert!(project.text(MANIFEST).unwrap().contains("# keep comment"));
        assert!(
            project
                .files
                .contains_key(&format!("effects/{}.wgsl", preset.id))
        );
        let (_, loaded) = registry.inspect_project(&project).unwrap();
        let loaded = loaded.unwrap();
        assert!(
            loaded.warnings.is_empty(),
            "effect `{}` warnings: {:?}",
            preset.id,
            loaded.warnings
        );
        assert_eq!(loaded.skin.dialogue.shader_effects.len(), 1);
    }

    for preset in PRESET_MATERIALS {
        crate::validate_material(preset.wgsl)
            .unwrap_or_else(|e| panic!("material `{}` failed validation: {e}", preset.id));
        let mut project = template(ProjectKind::Skin, "editor.mat-test").unwrap();
        let target_path: Vec<String> = match preset.kind {
            PresetMaterialKind::Surface => vec!["dialogue".into(), "box".into(), "material".into()],
            PresetMaterialKind::Text => vec!["dialogue".into(), "text".into(), "material".into()],
            PresetMaterialKind::Reveal => vec![
                "dialogue".into(),
                "reveal".into(),
                "entrance".into(),
                "material".into(),
            ],
        };
        apply_preset_material(&mut project, preset.id, &target_path).unwrap();
        assert!(
            project
                .files
                .contains_key(&format!("materials/{}.wgsl", preset.id))
        );
        let (_, loaded) = registry.inspect_project(&project).unwrap();
        let loaded = loaded.unwrap();
        assert!(
            loaded.warnings.is_empty(),
            "material `{}` warnings: {:?}",
            preset.id,
            loaded.warnings
        );
        assert!(loaded.skin.material_programs.contains_key(preset.id));
    }
}

#[test]
fn params_presets_and_unbind_declaration_preserve_comments_and_resolve_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let mut project = template(ProjectKind::Skin, "editor.params-test").unwrap();
    project
        .set(
            MANIFEST,
            b"# skin header\n[chrome]\naccent = \"#7c6cf0\"\n\n[dialogue.box]\n# box fill\ncolor = { param = \"box_bg\" }\nradius = { param = \"corner\" }\n"
                .to_vec(),
        )
        .unwrap();

    let color_spec = crate::ParamSpec {
        kind: crate::ParamType::Color,
        default: Some(ParamValue::Text("#1a2b3c".into())),
        name: BTreeMap::from([("en-US".into(), "Box Color".into())]),
        alpha: Some(false),
        ..Default::default()
    };
    let radius_spec = crate::ParamSpec {
        kind: crate::ParamType::Number,
        default: Some(ParamValue::Number(14.0)),
        min: Some(0.0),
        max: Some(32.0),
        step: Some(2.0),
        unit: Some("px".into()),
        ..Default::default()
    };
    apply_param(&mut project, "box_bg", &color_spec).unwrap();
    apply_param(&mut project, "corner", &radius_spec).unwrap();

    // Update [presets.dark] while preserving any existing order field.
    let text_with_preset = format!(
        "{}\n[presets.dark]\n# dark mode\norder = 1\nvalues = {{ box_bg = \"#000000\" }}\n",
        project.text(MANIFEST).unwrap()
    );
    project.set(MANIFEST, text_with_preset.into_bytes()).unwrap();
    apply_preset(
        &mut project,
        "dark",
        &BTreeMap::from([("zh-CN".into(), "暗夜".into()), ("en-US".into(), "Dark".into())]),
        &BTreeMap::from([
            ("box_bg".into(), ParamValue::Text("#111111".into())),
            ("corner".into(), ParamValue::Number(8.0)),
        ]),
    )
    .unwrap();

    let (_, loaded) = registry.inspect_project(&project).unwrap();
    let skin = loaded.unwrap().skin;
    assert_eq!(skin.presets["dark"].order, Some(1));
    assert_eq!(skin.dialogue.box_.radius, 14.0);

    // Unbind both fields: literal defaults restored, comments kept, no { param = ... } left.
    let color_path = vec!["dialogue".into(), "box".into(), "color".into()];
    let radius_path = vec!["dialogue".into(), "box".into(), "radius".into()];
    unbind_declaration(&mut project, MANIFEST, &color_path, None).unwrap();
    unbind_declaration(&mut project, MANIFEST, &radius_path, None).unwrap();

    let skin_text = project.text(MANIFEST).unwrap();
    assert!(skin_text.contains("# skin header\n"), "{skin_text}");
    assert!(skin_text.contains("# box fill\n"), "{skin_text}");
    assert!(skin_text.contains("# dark mode\n"), "{skin_text}");
    let doc = parse_document(skin_text).unwrap();
    assert!(!bound_at(&doc, &color_path));
    assert!(!bound_at(&doc, &radius_path));
    assert_eq!(
        value_at(&doc, &color_path).and_then(PropertyValue::as_str),
        Some("#1a2b3c")
    );
    assert_eq!(
        value_at(&doc, &radius_path).and_then(PropertyValue::as_integer),
        Some(14)
    );
    registry.inspect_project(&project).unwrap();
}
