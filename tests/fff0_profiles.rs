// SPDX-License-Identifier: GPL-3.0-only

use lumalink::model::*;
use lumalink::protocol::fff0::*;
use serde_json::{Value, json};

fn candidate(local: Option<&str>, system: Option<&str>) -> Candidate {
    Candidate {
        binding: Binding {
            adapter: "adapter".into(),
            peripheral: "device".into(),
        },
        local_name: local.map(String::from),
        system_name: system.map(String::from),
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: None,
        source: Observation::Advertisement,
    }
}

#[test]
fn matches_typescript_names_and_all_capability_flags() {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/fff0/profiles.json")).unwrap();
    let mut names = std::collections::BTreeSet::new();
    let mut matched = 0;
    for row in &rows {
        let name = row["name"].as_str().unwrap();
        assert!(names.insert(name));
        let actual = profile(name).map(|p| {
            matched += 1;
            assert_eq!(p.key.driver, Driver::Fff0);
            assert_eq!(p.verification, Verification::Experimental);
            assert_eq!(p.outputs.len(), 1);
            let caps = &p.outputs[&Output::Main];
            assert!(caps.power);
            assert_eq!(caps.brightness, Some(Percent::ZERO..=Percent::FULL));
            assert_eq!(caps.speed, Some(Percent::ZERO..=Percent::FULL));
            json!({
                "rgb": caps.rgb, "white": caps.white, "cct": caps.ct,
                "speed": caps.speed.is_some(), "effects": caps.effects.is_some(),
                "scenes": caps.hardware_scenes, "custom": caps.custom_sequence,
                "sensitivity": caps.microphone,
            })
        });
        assert_eq!(
            actual.unwrap_or(Value::Null),
            row.get("caps").unwrap().clone(),
            "{name}"
        );
    }
    assert_eq!((names.len(), matched), (40, 24));
}

#[test]
fn alias_and_advertised_service_cannot_select_driver() {
    let mut c = candidate(None, None);
    c.services.insert(SERVICE);
    let mut record = DeviceRecord::new(DeviceId(1.try_into().unwrap()), "MELK-OA21 A1".into());
    record.binding = Some(c.binding.clone());
    assert!(profile(&record.alias).is_some());
    assert_eq!(identify(&c), Err(NameError::Missing));
    for name in ["BLEDIM", "LanQianTech", "XMELK-OA21", "MELK", "CoolLED"] {
        c.local_name = Some(name.into());
        assert_eq!(identify(&c), Err(NameError::Unrecognized));
    }
}

#[test]
fn oa21_needs_no_advertised_service_and_keeps_source_and_spelling() {
    let mut c = candidate(None, Some("MELK"));
    assert_eq!(identify(&c), Err(NameError::Unrecognized));
    c.local_name = Some("melk-oa21 a1".into());
    let found = identify(&c).unwrap();
    assert_eq!(found.source, NameSource::Local);
    assert_eq!(found.name, "melk-oa21 a1");
    assert_eq!(found.profile, profile("MELK-OA21 A1").unwrap());
    let mut cached = candidate(Some(""), Some("MELK-OA21 A1"));
    cached.services.insert(SERVICE);
    cached.source = Observation::SystemCache;
    let other = identify(&cached).unwrap();
    assert_eq!(other.source, NameSource::System);
    assert_eq!(other.profile, found.profile);
}

#[test]
fn conflicting_profiles_require_resolution() {
    for (a, b) in [
        ("MELK-OC", "ELK-BLEDOM"),
        ("MELK-OW", "MELK-OBCT"),
        ("MELK-OC", "bledim"),
        ("LanQianTech", "XSL-Light"),
        ("ELK-INTRO", "ELK-BLEDOM"),
    ] {
        assert_eq!(
            identify(&candidate(Some(a), Some(b))),
            Err(NameError::Conflict)
        );
    }
    let c = candidate(Some("MELK-OC"), Some("melk-oc"));
    assert_eq!(identify(&c).unwrap().source, NameSource::Local);
}

#[test]
fn oa21_rejects_white_and_ct_while_ow_and_obct_enable_them_separately() {
    let white = Command::Mode(Mode::White(Percent::FULL));
    let ct = Command::Mode(Mode::Ct(WhiteMix {
        warm: Percent::ZERO,
    }));
    for (name, w, t) in [
        ("MELK-OA21 A1", false, false),
        ("MELK-OW", true, false),
        ("MELK-OBCT", false, true),
        ("MELK-CT", false, false),
        ("MELK-OWCT", true, true),
    ] {
        let p = profile(name).unwrap();
        assert_eq!(p.validate_command(Output::Main, white).is_ok(), w, "{name}");
        assert_eq!(p.validate_command(Output::Main, ct).is_ok(), t, "{name}");
        assert_eq!(
            p.validate_command(Output::Spi, white),
            Err(ModelError::MissingOutput(Output::Spi))
        );
    }
}

#[test]
fn catalogs_scenes_and_microphone_follow_the_variant() {
    for name in [
        "MELK-OC",
        "ELK-BLEDOM",
        "ELK~1",
        "ELK_1",
        "XSL-Light",
        "CLK-1",
    ] {
        let p = profile(name).unwrap();
        let melk = name == "MELK-OC";
        let catalog = if melk { Catalog::Melk } else { Catalog::Lotus };
        let caps = &p.outputs[&Output::Main];
        assert_eq!(caps.effects, Some(catalog));
        assert_eq!(caps.hardware_scenes, melk);
        assert!(!caps.custom_sequence);
        for cmd in [
            Command::Microphone(true),
            Command::Sensitivity(Percent::FULL),
        ] {
            p.validate_command(Output::Main, cmd).unwrap();
        }
        let scene = EffectKey {
            driver: Driver::Fff0,
            catalog,
            kind: EffectKind::HardwareScene,
            id: 5,
        };
        let cmd = Command::Mode(Mode::Effect {
            brightness: None,
            key: scene,
            speed: None,
        });
        assert_eq!(p.validate_command(Output::Main, cmd).is_ok(), melk);
    }
}

const FFF1: u128 = 0x0000fff1_0000_1000_8000_00805f9b34fb;
const WRITE: Characteristic = Characteristic {
    uuid: 0x0000fff3_0000_1000_8000_00805f9b34fb,
    notify: false,
    write: true,
    write_without_response: false,
};
fn service(characteristics: &[Characteristic]) -> Service {
    Service {
        uuid: 0x0000fff0_0000_1000_8000_00805f9b34fb,
        characteristics: characteristics.to_vec(),
    }
}

#[test]
fn requires_writable_fff3_under_fff0_with_no_fallback() {
    let c = candidate(Some("MELK-OA21 A1"), None);
    let m = identify(&c).unwrap();
    let wrong = Characteristic {
        uuid: FFF1,
        ..WRITE
    };
    let read = Characteristic {
        write: false,
        ..WRITE
    };
    assert_eq!(m.verify_gatt(&[]), Err(GattError::MissingService));
    for chars in [
        &[][..],
        &[wrong],
        &[Characteristic {
            uuid: WRITE_CHAR + 1,
            ..WRITE
        }],
    ] {
        assert_eq!(
            m.verify_gatt(&[service(chars)]),
            Err(GattError::MissingCharacteristic)
        );
    }
    assert_eq!(
        m.verify_gatt(&[service(&[wrong, read])]),
        Err(GattError::NotWritable)
    );
    let other = Service {
        uuid: FFF1,
        characteristics: vec![WRITE],
    };
    assert_eq!(
        m.verify_gatt(&[service(&[wrong]), other]),
        Err(GattError::WrongParent)
    );
}

#[test]
fn prefers_without_response_only_on_the_right_characteristic() {
    let c = candidate(Some("ELK~1"), None);
    let m = identify(&c).unwrap();
    let both = Characteristic {
        write_without_response: true,
        ..WRITE
    };
    let fast = Characteristic {
        write: false,
        ..both
    };
    let wrong = Characteristic { uuid: FFF1, ..both };
    assert_eq!(
        m.verify_gatt(&[service(&[wrong, WRITE])]),
        Ok(WriteMode::WithResponse)
    );
    for chars in [&[both][..], &[fast], &[WRITE, fast], &[fast, WRITE]] {
        assert_eq!(
            m.verify_gatt(&[service(chars)]),
            Ok(WriteMode::WithoutResponse)
        );
    }
}
