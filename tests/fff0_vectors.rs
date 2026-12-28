// SPDX-License-Identifier: GPL-3.0-only

use lumalink::model::{Catalog, Command, Driver, EffectKey, EffectKind, Mode, Output as Target};
use lumalink::protocol::{
    catalog,
    fff0::{Encoder, WireCommand, WireError},
};

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

const REFERENCE: &[u8] = include_bytes!("fixtures/fff0/vectors.json");

#[derive(Deserialize, PartialEq, Debug)]
struct Corpus {
    revision: String,
    cases: Vec<Case>,
    #[serde(flatten)]
    metadata: Value,
}

#[derive(Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    source: String,
    name: String,
    variant: String,
    steps: Vec<Step>,
}

#[derive(Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Step {
    call: Vec<Value>,
    expected: Output,
}

#[derive(Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Output {
    status: String,
    frames: Vec<String>,
}

fn corpus() -> Corpus {
    serde_json::from_slice(REFERENCE).unwrap()
}

fn decode(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("invalid hex: {hex}"));
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

// The frame index spans all steps of one case. Both indices start at zero.
fn compare(expected: &Corpus, actual: &Corpus) -> Result<(), String> {
    if expected.revision != actual.revision || expected.metadata != actual.metadata {
        return Err("different source revision or context".into());
    }
    if expected.cases.len() != actual.cases.len() {
        return Err("different case count".into());
    }
    for (a, b) in expected.cases.iter().zip(&actual.cases) {
        let id = &a.id;
        if a.id != b.id || a.name != b.name || a.variant != b.variant || a.source != b.source {
            return Err(format!("{id}: different case or order"));
        }
        if a.steps.len() != b.steps.len() {
            return Err(format!("{id}: different step count"));
        }
        let mut frame = 0;
        for (index, (left, right)) in a.steps.iter().zip(&b.steps).enumerate() {
            let at = format!("{id} step {index}");
            if left.call != right.call {
                return Err(format!("{at}: different input or order"));
            }
            let (x, y) = (&left.expected, &right.expected);
            if x.status != y.status {
                return Err(format!("{at}: expected {}, got {}", x.status, y.status));
            }
            if x.frames.len() != y.frames.len() {
                return Err(format!("{at} frame {frame}: different frame count"));
            }
            for (reference, candidate) in x.frames.iter().zip(&y.frames) {
                let pos = format!("{at} frame {frame}");
                let parse = |s: &str| decode(s).map_err(|e| format!("{pos}: {e}"));
                let (want, got) = (parse(reference)?, parse(candidate)?);
                if want.len() != got.len() {
                    return Err(format!(
                        "{pos}: expected {} bytes, got {}",
                        want.len(),
                        got.len()
                    ));
                }
                for (i, (w, g)) in want.iter().zip(&got).enumerate() {
                    if w != g {
                        return Err(format!("{pos} byte {i}: expected {w:02X}, got {g:02X}"));
                    }
                }
                frame += 1;
            }
        }
    }
    Ok(())
}

#[test]
fn every_input_has_an_explicit_result() {
    let data = corpus();
    assert_eq!(data.revision, "71b1f0425bdd387911a0fcf406cb6d70982091db");
    assert_eq!(data.metadata["driver"], "fff0");
    assert_eq!(data.metadata["schema"], 1);
    let mut ids = BTreeSet::new();
    let mut counts = [0; 3];
    for case in &data.cases {
        assert!(!case.id.is_empty() && ids.insert(&case.id));
        assert!(!case.source.is_empty() && !case.name.is_empty() && !case.steps.is_empty());
        assert!(matches!(case.variant.as_str(), "melk" | "lotus"));
        for step in &case.steps {
            let (method, args) = step.call.split_first().expect("empty call");
            let expected = &step.expected;
            let name = method.as_str().unwrap();
            let valid = match (name, args) {
                ("customEffect" | "onConnect", []) => true,
                ("power" | "soundEnable", [Value::Bool(_)]) => true,
                ("brightness" | "speed" | "white" | "soundSensitivity", [Value::Number(_)]) => true,
                ("cct", [Value::Number(_), Value::Number(_)]) => true,
                ("rgb", [Value::Number(_), Value::Number(_), Value::Number(_)]) => true,
                ("soundMode", [Value::Number(_), Value::String(source)]) => {
                    matches!(source.as_str(), "mic" | "music")
                }
                ("effect", [effect]) => effect["id"].as_u64().is_some_and(|id| id <= 255),
                _ => false,
            };
            assert!(valid, "{}: {step:?}", case.id);
            match (name, expected.status.as_str(), expected.frames.as_slice()) {
                ("customEffect", "unsupported", []) => counts[1] += 1,
                ("onConnect", "no_frames", []) => counts[2] += 1,
                ("customEffect" | "onConnect", _, _) => panic!("{}: {step:?}", case.id),
                (_, "frames", [hex]) => {
                    let bytes = decode(hex).unwrap();
                    assert_eq!(bytes.len(), 9, "{}", case.id);
                    assert_eq!((bytes[0], bytes[8]), (0x7e, 0xef), "{}", case.id);
                    counts[0] += 1;
                }
                _ => panic!("{}: {step:?}", case.id),
            }
        }
    }
    assert_eq!(counts, [429, 2, 1]);
    assert_eq!(ids.len(), 427);
    for (prefix, n) in [("ts-", 22), ("emit-", 48), ("oa21-", 27)] {
        assert_eq!(ids.iter().filter(|id| id.starts_with(prefix)).count(), n);
    }
}

#[test]
fn catalog_keys_are_unique_and_scoped() {
    let mut keys = BTreeSet::new();
    let mut counts = [0; 3];
    for case in corpus()
        .cases
        .iter()
        .filter(|c| c.id.starts_with("catalog-"))
    {
        let [step] = case.steps.as_slice() else {
            panic!("{}", case.id)
        };
        assert_eq!(step.call[0], "effect");
        let effect = &step.call[1];
        let id = effect["id"].as_u64().unwrap();
        let (kind, index) = match (case.variant.as_str(), effect["group"] == "Scenes") {
            ("melk", false) => ("melk", 0),
            ("melk", true) => ("scene", 1),
            ("lotus", false) => ("lotus", 2),
            _ => panic!("{}", case.id),
        };
        assert_eq!(case.id, format!("catalog-{kind}-{id}"));
        assert!(keys.insert((kind, id)));
        counts[index] += 1;
    }
    assert_eq!(counts, [213, 28, 29]);
}

#[test]
fn compare_export() {
    let reference = corpus();
    let actual = if let Some(path) = std::env::var_os("FFF0_CANDIDATE") {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    } else {
        // Override selected outputs with independent anchors from the approved plan.
        let mut data = corpus();
        for (id, index, hex) in [
            ("ts-15", 0, "7E0404010001FF00EF"),
            ("ts-17", 0, "7E070503FF000010EF"),
            ("ts-18", 0, "7E040132FFFFFF00EF"),
            ("ts-31", 0, "7E0503C106FFFF00EF"),
            ("ts-41", 0, "7E05310507FFFF01EF"),
            ("evening", 0, "7E040119FFFFFF00EF"),
            ("evening", 1, "7E070503FF702010EF"),
        ] {
            let case = data.cases.iter_mut().find(|c| c.id == id).unwrap();
            case.steps[index].expected.frames[0] = hex.into();
        }
        data
    };
    if let Err(message) = compare(&reference, &actual) {
        panic!("{message}");
    }
}

#[test]
fn detects_one_changed_byte_in_second_frame() {
    let mut changed = corpus();
    let case = changed
        .cases
        .iter_mut()
        .find(|c| c.id == "evening")
        .unwrap();
    case.steps[1].expected.frames[0].replace_range(10..12, "71");
    assert_eq!(
        compare(&corpus(), &changed).unwrap_err(),
        "evening step 1 frame 1 byte 5: expected 70, got 71"
    );
}

#[test]
fn rejects_truncation_extra_frames_reordering_and_status_changes() {
    let original = corpus();
    let mut changed = corpus();
    changed.cases[0].steps[0].expected.frames[0].truncate(16);
    assert!(
        compare(&original, &changed)
            .unwrap_err()
            .contains("expected 9 bytes, got 8")
    );
    changed.cases[0].steps[0].expected.frames.clear();
    assert!(
        compare(&original, &changed)
            .unwrap_err()
            .contains("frame count")
    );
    let mut changed = corpus();
    changed.cases[0].steps[0].expected.frames.push("00".into());
    assert!(
        compare(&original, &changed)
            .unwrap_err()
            .contains("frame count")
    );
    let mut changed = corpus();
    changed.cases.last_mut().unwrap().steps.swap(0, 1);
    assert!(compare(&original, &changed).unwrap_err().contains("order"));
    let mut changed = corpus();
    changed
        .cases
        .iter_mut()
        .find(|c| c.id == "connect")
        .unwrap()
        .steps[0]
        .expected
        .status = "unsupported".into();
    assert!(
        compare(&original, &changed)
            .unwrap_err()
            .contains("no_frames")
    );
}

#[test]
fn rust_identifies_every_typescript_vector_variant() {
    let data = corpus();
    assert_eq!(data.cases.len(), 427);
    for case in data.cases {
        let profile = lumalink::protocol::fff0::profile(&case.name).expect(&case.id);
        assert_eq!(profile.key.variant, case.variant, "{}", case.id);
    }
}

fn wire_call(encoder: &Encoder, call: &[Value]) -> WireCommand {
    use WireCommand::*;
    let n = |v: &Value| v.as_f64().unwrap();
    match (call[0].as_str().unwrap(), &call[1..]) {
        ("onConnect", []) => OnConnect,
        ("customEffect", []) => CustomEffect,
        ("power", [Value::Bool(on)]) => Power(*on),
        ("rgb", [r, g, b]) => Rgb(n(r), n(g), n(b)),
        ("brightness", [v]) => Brightness(n(v)),
        ("speed", [v]) => Speed(n(v)),
        ("white", [v]) => White(n(v)),
        ("cct", [w, c]) => Cct(n(w), n(c)),
        ("soundEnable", [Value::Bool(on)]) => SoundEnable(*on),
        ("soundSensitivity", [v]) => SoundSensitivity(n(v)),
        ("soundMode", [v, Value::String(source)]) if matches!(source.as_str(), "mic" | "music") => {
            SoundMode(n(v))
        }
        ("effect", [fx]) => Effect(EffectKey {
            driver: Driver::Fff0,
            catalog: encoder.catalog(),
            kind: if fx["group"] == "Scenes" {
                EffectKind::HardwareScene
            } else {
                EffectKind::Effect
            },
            id: fx["id"].as_u64().unwrap().try_into().unwrap(),
        }),
        _ => panic!("unhandled input: {call:?}"),
    }
}

#[test]
fn rust_matches_every_typescript_byte_and_status() {
    let reference = corpus();
    let mut actual = corpus();
    let mut counts = [0; 3];
    for case in &mut actual.cases {
        let encoder = Encoder::new(&case.name).expect(&case.id);
        for step in &mut case.steps {
            let call = wire_call(&encoder, &step.call);
            let (index, status, frames) = match encoder.encode_wire(call) {
                Ok(Some(frame)) => (
                    0,
                    "frames",
                    vec![frame.iter().map(|b| format!("{b:02X}")).collect()],
                ),
                Ok(None) => (1, "no_frames", vec![]),
                Err(WireError::Unsupported) => (2, "unsupported", vec![]),
                Err(e) => panic!("{}: {e:?}", case.id),
            };
            counts[index] += 1;
            step.expected = Output {
                status: status.into(),
                frames,
            };
        }
    }
    compare(&reference, &actual).unwrap();
    assert_eq!(counts, [429, 1, 2]);
    println!(
        "{} cases, {} results, {} frames, {} bytes, 0 differences",
        actual.cases.len(),
        counts.iter().sum::<usize>(),
        counts[0],
        counts[0] * std::mem::size_of::<lumalink::protocol::fff0::Frame>()
    );
}

#[test]
fn domain_catalog_matches_every_entry_in_order_and_in_full() {
    let data = corpus();
    let mut cases = data.cases.iter().filter(|c| c.id.starts_with("catalog-"));
    let mut counts = [0; 3];
    for (name, table) in [
        ("MELK-OA21 A1", Catalog::Melk),
        ("ELK-BLEDOM", Catalog::Lotus),
    ] {
        let encoder = Encoder::new(name).unwrap();
        for entry in catalog::entries(table) {
            let case = cases.next().unwrap();
            let step = &case.steps[0];
            let key = entry.key;
            let (kind, i) = match (table, key.kind) {
                (Catalog::Melk, EffectKind::Effect) => ("melk", 0),
                (Catalog::Melk, EffectKind::HardwareScene) => ("scene", 1),
                (Catalog::Lotus, EffectKind::Effect) => ("lotus", 2),
                _ => panic!("{entry:?}"),
            };
            assert_eq!(case.id, format!("catalog-{kind}-{}", key.id));
            assert_eq!(case.name, name);
            assert!(!entry.name.is_empty());
            assert_eq!(entry.group, step.call[1]["group"].as_str());
            assert_eq!(catalog::find(key), Some(entry));
            let command = Command::Mode(Mode::Effect {
                key,
                speed: None,
                brightness: None,
            });
            let frames = encoder.encode(Target::Main, command).unwrap();
            assert_eq!(frames.len(), 1);
            assert_eq!(
                frames[0].as_slice(),
                decode(&step.expected.frames[0]).unwrap(),
                "{}",
                case.id
            );
            counts[i] += 1;
        }
    }
    assert!(cases.next().is_none());
    assert_eq!(counts, [213, 28, 29]);
}
