use super::*;
use crate::DirFiles;
use std::fs;

fn test_nthz_bytes() -> Vec<u8> {
    use std::io::Write as _;
    let glyph = [1u8, 1, 0, 0, 0, 2, 0, 0, 0, 0];
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&glyph).unwrap();
    let payload = encoder.finish().unwrap();
    let meta = br#"{"format":2,"notice":"test","source":"test","source_sha256":"0"}"#;
    let mut out = Vec::from(*b"NTHZ\0\0\0\x01");
    out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&64u32.to_le_bytes());
    out.extend_from_slice(meta);
    out.extend_from_slice(&('心' as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(glyph.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&(glyph.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

fn spec(path: &str, format: DataFormat) -> DataSpec {
    DataSpec {
        path: path.into(),
        format,
        format_version: 1,
        source: "test".into(),
        license: "CC0-1.0".into(),
        constraints: None,
    }
}

fn json(text: &str, constraints: JsonConstraints) -> Result<Arc<LoadedData>, String> {
    let mut spec = spec("d", DataFormat::Json);
    spec.constraints = Some(constraints);
    parse_data(&spec, text.as_bytes(), true)
}

#[test]
fn declared_format_wins_over_missing_or_wrong_extension() {
    let dir = tempfile::tempdir().unwrap();
    let strokes = test_nthz_bytes();
    fs::write(dir.path().join("strokes"), &strokes).unwrap();
    fs::write(dir.path().join("strokes.json"), &strokes).unwrap();
    fs::write(dir.path().join("words.txt"), r#"{"a": [1, 2]}"#).unwrap();
    fs::write(dir.path().join("notes.json"), "not json\nsecond line\n").unwrap();
    let files = DirFiles::new(dir.path());
    for path in ["strokes", "strokes.json"] {
        let data = load_data(&files, &spec(path, DataFormat::Nthz), path, true).unwrap();
        assert!(matches!(&data.value, DataValue::Strokes(s) if s.len() == 1));
        // The same bytes declared as JSON are refused, whatever the name says.
        assert!(load_data(&files, &spec(path, DataFormat::Json), path, true).is_err());
    }
    let words = load_data(
        &files,
        &spec("words.txt", DataFormat::Json),
        "words.txt",
        true,
    )
    .unwrap();
    assert!(matches!(&words.value, DataValue::Json(v) if v["a"][1] == 2));
    let notes = load_data(
        &files,
        &spec("notes.json", DataFormat::Text),
        "notes.json",
        true,
    )
    .unwrap();
    assert_eq!(
        notes
            .query(&DataQuery::Lines { start: 0, count: 5 })
            .unwrap(),
        serde_json::json!(["not json", "second line"])
    );
}

#[test]
fn unknown_formats_and_versions_are_rejected() {
    let base = "path='d'\nsource='s'\nlicense='l'\n";
    for bad in [
        "format='yaml'\nformat_version=1\n",
        "format='JSON'\nformat_version=1\n",
        "format='json'\nformat_version=1\nunknown=1\n",
    ] {
        assert!(
            toml::from_str::<DataSpec>(&format!("{base}{bad}")).is_err(),
            "{bad}"
        );
    }
    for (format, version) in [
        (DataFormat::Json, 2),
        (DataFormat::Nthz, 2),
        (DataFormat::Text, 0),
    ] {
        let mut spec = spec("d", format);
        spec.format_version = version;
        assert!(spec.validate("d").is_err());
        assert!(parse_data(&spec, b"{}", true).is_err());
    }
    let mut text = spec("d", DataFormat::Text);
    text.constraints = Some(JsonConstraints::default());
    assert!(text.validate("d").is_err(), "constraints are JSON-only");
    for (id, path) in [
        ("Bad", "d"),
        ("d", "../d"),
        ("d", "C:/d"),
        ("d", "pkg:other/d"),
        ("d/x", "d"),
    ] {
        assert!(
            spec(path, DataFormat::Json).validate(id).is_err(),
            "{id} {path}"
        );
    }
}

#[test]
fn json_constraints_cover_type_required_items_depth_strings_and_numbers() {
    let ok = JsonConstraints {
        root: Some(JsonType::Object),
        required: vec!["items".into()],
        max_depth: Some(4),
        max_items: Some(10),
        max_string: Some(8),
        number_range: Some([0., 10.]),
    };
    assert!(json(r#"{"items": [1, 2, "short"]}"#, ok.clone()).is_ok());
    for (text, why) in [
        ("[1]", "root type"),
        (r#"{"other": 1}"#, "required"),
        (r#"{"items": [[[[1]]]]}"#, "depth"),
        (r#"{"items": [1,1,1,1,1,1,1,1,1,1,1]}"#, "items"),
        (r#"{"items": "far too long"}"#, "string"),
        (r#"{"items": 1, "very long key": 1}"#, "key"),
        (r#"{"items": 11}"#, "range"),
        (r#"{"items": -1}"#, "range"),
        (r#"{"items": 1"#, "syntax"),
    ] {
        assert!(json(text, ok.clone()).is_err(), "{why}");
    }
}

#[test]
fn deep_json_nesting_fails_without_exhausting_the_stack() {
    let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
    assert!(json(&deep, JsonConstraints::default()).is_err());
    let within = format!("{}{}", "[".repeat(40), "]".repeat(40));
    assert!(
        json(&within, JsonConstraints::default()).is_err(),
        "default depth is 32"
    );
    let limit = JsonConstraints {
        max_depth: Some(64),
        ..Default::default()
    };
    let data = json(&within, limit).unwrap();
    assert!(
        data.query(&DataQuery::Whole {}).is_err(),
        "results deeper than the script boundary allows are refused"
    );
}

#[test]
fn malformed_nthz_offsets_and_inflation_bombs_are_rejected() {
    let nthz = spec("s", DataFormat::Nthz);
    let strokes = test_nthz_bytes();
    assert!(parse_data(&nthz, &strokes[..strokes.len().min(100) - 1], true).is_err());
    let metadata_len = u32::from_le_bytes(strokes[8..12].try_into().unwrap()) as usize;
    let count = u32::from_le_bytes(strokes[12..16].try_into().unwrap()) as usize;
    let table = 24 + metadata_len + count * 12;
    let mut offset = strokes.clone();
    offset[table..table + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(
        parse_data(&nthz, &offset, true).is_err(),
        "block offset overflow"
    );
    // A block declaring a tiny raw length inflates past it: a decompression bomb.
    let mut bomb = strokes;
    bomb[table + 8..table + 12].copy_from_slice(&1u32.to_le_bytes());
    assert!(parse_data(&nthz, &bomb, true).is_err());
}

#[test]
fn raw_budgets_are_checked_before_reading() {
    #[derive(Debug)]
    struct Oversized;
    impl SkinFiles for Oversized {
        fn read(&self, _: &str) -> Result<Vec<u8>, FileError> {
            panic!("oversized data must never be read");
        }
        fn file_len(&self, _: &str) -> Result<u64, FileError> {
            Ok(DataFormat::Json.max_raw() + 1)
        }
        fn list(&self) -> Vec<String> {
            vec!["d".into()]
        }
    }
    assert!(load_data(&Oversized, &spec("d", DataFormat::Json), "d", true).is_err());
    assert!(parse_data(&spec("d", DataFormat::Text), &vec![b'a'; 5 << 20], true).is_err());
}

#[test]
fn queries_are_bounded_and_typed_per_format() {
    let big: Vec<_> = (0..20_000).map(|i| format!("entry-{i}")).collect();
    let data = json(
        &serde_json::to_string(&big).unwrap(),
        JsonConstraints::default(),
    )
    .unwrap();
    let error = data.query(&DataQuery::Whole {}).unwrap_err();
    assert!(error.contains("exceeds"), "{error}");
    let slice = data
        .query(&DataQuery::Slice {
            pointer: String::new(),
            start: 3,
            count: 2,
        })
        .unwrap();
    assert_eq!(slice, serde_json::json!(["entry-3", "entry-4"]));
    assert!(
        data.query(&DataQuery::Slice {
            pointer: String::new(),
            start: 0,
            count: MAX_QUERY_ROWS + 1,
        })
        .is_err()
    );
    assert_eq!(
        data.query(&DataQuery::Pointer {
            pointer: "/7".into()
        })
        .unwrap(),
        "entry-7"
    );
    assert!(
        data.query(&DataQuery::Pointer {
            pointer: "/x".into()
        })
        .is_err()
    );
    assert_eq!(data.query(&DataQuery::Info {}).unwrap()["items"], 20_000);
    assert!(
        data.query(&DataQuery::Glyph {
            character: "心".into()
        })
        .is_err(),
        "queries are typed by the declared format"
    );
    let strokes = parse_data(&spec("s", DataFormat::Nthz), &test_nthz_bytes(), false).unwrap();
    let glyph = strokes
        .query(&DataQuery::Glyph {
            character: "心".into(),
        })
        .unwrap();
    assert_eq!(glyph["strokes"].as_array().unwrap().len(), 1);
    assert_eq!(glyph["strokes"][0][0][0], "M");
    assert!(
        strokes
            .query(&DataQuery::Glyph {
                character: "心心".into()
            })
            .is_err()
    );
    assert!(
        strokes.query(&DataQuery::Whole {}).is_err(),
        "binary data is never returned whole"
    );
}

#[test]
fn parsed_values_are_shared_by_content_hash_and_format_version() {
    let a = parse_data(&spec("a", DataFormat::Text), b"same", true).unwrap();
    let b = parse_data(&spec("other/b", DataFormat::Text), b"same", true).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    let c = parse_data(&spec("a", DataFormat::Json), b"\"same\"", true).unwrap();
    assert!(!Arc::ptr_eq(&a, &c));
    assert!(
        json(
            "\"same\"",
            JsonConstraints {
                max_string: Some(3),
                ..Default::default()
            }
        )
        .is_err(),
        "cached bytes must still satisfy this declaration's constraints"
    );
}
