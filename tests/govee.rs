// SPDX-License-Identifier: GPL-3.0-only

#[path = "support/mock.rs"]
#[allow(dead_code)]
mod mock;

use lumalink::{
    app::session::Session,
    model::{
        Binding, Candidate, Command, DeviceId, Driver, Mode, Observation, OperationId, Outcome,
        Output, Percent, Phase, Rgb, WhiteMix,
        gatt::{Attribute, Characteristic, Service, WriteMode},
    },
    protocol::{
        self, GattError, NameError, fff0,
        govee::{self, NOTIFY_CHAR, SERVICE, WRITE_CHAR},
    },
};
use mock::{Action, MockLink, Step, Trace};
use std::num::NonZeroU128;
use tokio::time::{Duration, Instant};

fn candidate(local: Option<&str>, system: Option<&str>) -> Candidate {
    Candidate {
        binding: Binding {
            adapter: "hci0".into(),
            peripheral: "dev_A4_C1_38_11_22_33".into(),
        },
        local_name: local.map(String::from),
        system_name: system.map(String::from),
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: Some(-55),
        source: Observation::Advertisement,
    }
}

fn verify_xor_frame(frame: &[u8], expected_prefix: &[u8]) {
    assert_eq!(frame.len(), 20, "Govee frame must be exactly 20 bytes");
    assert_eq!(&frame[..expected_prefix.len()], expected_prefix);
    assert!(
        frame[expected_prefix.len()..19].iter().all(|&b| b == 0),
        "padding bytes must be zero"
    );
    let xor = frame[..19].iter().fold(0u8, |acc, &b| acc ^ b);
    assert_eq!(frame[19], xor, "XOR checksum mismatch");
}

#[test]
fn identifies_govee_rgb_and_rgbic_and_rejects_conflicts() {
    for (name, expected_variant) in [
        ("Govee_H6159_A1B2", "govee_rgb"),
        ("ihoment_H6104_1234", "govee_rgb"),
        ("GBK_H6008_00FF", "govee_rgb"),
        ("Govee_H617A_99AA", "govee_rgbic"),
        ("GBK_H618A_55CC", "govee_rgbic"),
        ("ihoment_H61A0_1122", "govee_rgbic"),
    ] {
        let c = candidate(Some(name), None);
        let m = protocol::identify(&c).expect(name);
        assert_eq!(m.driver, Driver::Govee);
        assert_eq!(protocol::driver_name(m.driver), "govee");
        assert_eq!(m.profile.key.variant, expected_variant);
        let caps = &m.profile.outputs[&Output::Main];
        assert!(caps.power && caps.rgb && caps.brightness == Some(Percent::ZERO..=Percent::FULL));
        assert!(!caps.white && !caps.ct && caps.effects.is_none() && !caps.microphone);
    }

    // Intra-driver RGB vs RGBIC conflict and cross-driver conflicts must be rejected.
    assert_eq!(
        protocol::identify(&candidate(
            Some("Govee_H6159_A1B2"),
            Some("Govee_H617A_A1B2")
        )),
        Err(NameError::Conflict)
    );
    assert_eq!(
        protocol::identify(&candidate(
            Some("Govee_H6159_A1B2"),
            Some("LEDnetWF010033C5C1F6")
        )),
        Err(NameError::Conflict)
    );
    assert_eq!(
        protocol::identify(&candidate(Some("Govee_1234"), None)),
        Err(NameError::Unrecognized)
    );
}

#[test]
fn verifies_govee_gatt_layout_and_optional_notify() {
    let c = candidate(Some("Govee_H6159_A1B2"), None);
    let matched = protocol::identify(&c).unwrap();

    let full = vec![Service {
        uuid: SERVICE,
        characteristics: vec![
            Characteristic {
                uuid: WRITE_CHAR,
                write: true,
                write_without_response: true,
                notify: false,
            },
            Characteristic {
                uuid: NOTIFY_CHAR,
                write: false,
                write_without_response: false,
                notify: true,
            },
        ],
    }];
    let target = matched.verify_gatt(&full).unwrap();
    assert_eq!(target.mode, WriteMode::WithoutResponse);
    assert_eq!(
        target.notify,
        Some(Attribute {
            service: SERVICE,
            characteristic: NOTIFY_CHAR,
        })
    );
    assert_eq!(
        protocol::full_uuid(SERVICE),
        "00010203-0405-0607-0809-0a0b0c0d1910"
    );

    let wrong_svc = vec![Service {
        uuid: fff0::SERVICE,
        characteristics: vec![Characteristic {
            uuid: WRITE_CHAR,
            write: true,
            write_without_response: true,
            notify: false,
        }],
    }];
    assert_eq!(matched.verify_gatt(&wrong_svc), Err(GattError::WrongParent));
}

#[test]
fn encodes_govee_rgb_and_rgbic_frames_and_rejects_unsupported() {
    let rgb_enc = protocol::encoder(Driver::Govee, "Govee_H6159_A1B2").unwrap();
    verify_xor_frame(
        rgb_enc.encode(Output::Main, Command::Power(true)).unwrap()[0].as_slice(),
        &[0x33, 0x01, 0x01],
    );
    assert_eq!(
        rgb_enc.encode(Output::Main, Command::Power(true)).unwrap()[0].as_slice()[19],
        0x33
    );
    verify_xor_frame(
        rgb_enc.encode(Output::Main, Command::Power(false)).unwrap()[0].as_slice(),
        &[0x33, 0x01, 0x00],
    );
    assert_eq!(
        rgb_enc.encode(Output::Main, Command::Power(false)).unwrap()[0].as_slice()[19],
        0x32
    );
    verify_xor_frame(
        rgb_enc
            .encode(Output::Main, Command::Brightness(Percent::FULL))
            .unwrap()[0]
            .as_slice(),
        &[0x33, 0x04, 0xFF],
    );
    verify_xor_frame(
        rgb_enc
            .encode(
                Output::Main,
                Command::Mode(Mode::Rgb(Rgb {
                    red: 0xFF,
                    green: 0x70,
                    blue: 0x20,
                })),
            )
            .unwrap()[0]
            .as_slice(),
        &[0x33, 0x05, 0x02, 0xFF, 0x70, 0x20],
    );

    // RGBIC uses 0..=100 brightness and segmented 0x05 0x15 0x01 ... FF 7F color frames.
    let ic_enc = protocol::encoder(Driver::Govee, "Govee_H617A_99AA").unwrap();
    verify_xor_frame(
        ic_enc
            .encode(Output::Main, Command::Brightness(Percent::FULL))
            .unwrap()[0]
            .as_slice(),
        &[0x33, 0x04, 100],
    );
    verify_xor_frame(
        ic_enc
            .encode(
                Output::Main,
                Command::Mode(Mode::Rgb(Rgb {
                    red: 0x10,
                    green: 0x20,
                    blue: 0x30,
                })),
            )
            .unwrap()[0]
            .as_slice(),
        &[
            0x33, 0x05, 0x15, 0x01, 0x10, 0x20, 0x30, 0, 0, 0, 0, 0, 0xFF, 0x7F,
        ],
    );

    // Unsupported commands rejected cleanly.
    assert!(
        rgb_enc
            .encode(Output::Main, Command::Mode(Mode::White(Percent::FULL)))
            .is_err()
    );
    assert!(
        rgb_enc
            .encode(
                Output::Main,
                Command::Mode(Mode::Ct(WhiteMix {
                    warm: Percent::FULL
                }))
            )
            .is_err()
    );
    assert!(
        rgb_enc
            .encode(Output::Main, Command::Microphone(true))
            .is_err()
    );
}

#[tokio::test]
async fn govee_session_passive_readback_and_on_demand_query() {
    let enc = govee::Encoder::new("Govee_H617A_99AA").unwrap();
    let q = enc.state_query_frame().unwrap();
    verify_xor_frame(q.as_slice(), &[0xAA, 0x01]);
    assert_eq!(q.as_slice()[19], 0xAB);

    let mut notif_rgbic = [0u8; 20];
    notif_rgbic[..7].copy_from_slice(&[0xAA, 0x05, 0x15, 0x01, 0xAA, 0x55, 0x22]);
    notif_rgbic[19] = notif_rgbic[..19].iter().fold(0u8, |a, &b| a ^ b);
    let parsed = enc.parse_notification(&notif_rgbic).unwrap();
    assert_eq!(
        parsed.mode,
        Some(Mode::Rgb(Rgb {
            red: 0xAA,
            green: 0x55,
            blue: 0x22,
        }))
    );

    // Corrupted checksum rejected.
    let mut bad = notif_rgbic;
    bad[19] ^= 0x01;
    assert_eq!(enc.parse_notification(&bad), None);

    let trace = Trace::new();
    let c = candidate(Some("Govee_H617A_99AA"), None);
    let gatt = vec![Service {
        uuid: SERVICE,
        characteristics: vec![
            Characteristic {
                uuid: WRITE_CHAR,
                write: true,
                write_without_response: true,
                notify: false,
            },
            Characteristic {
                uuid: NOTIFY_CHAR,
                write: false,
                write_without_response: false,
                notify: true,
            },
        ],
    }];
    let steps = [
        Phase::Connect,
        Phase::Discover,
        Phase::Subscribe,
        Phase::Write,
        Phase::Write,
        Phase::Disconnect,
    ]
    .into_iter()
    .map(|p| Step(p, Duration::ZERO, Ok(())));
    let mut link = MockLink::new(trace.clone(), c.binding.clone(), gatt, steps);
    link.notifications
        .push_back((Duration::from_millis(5), notif_rgbic.to_vec()));

    let (session, worker) =
        Session::spawn(DeviceId(NonZeroU128::new(61).unwrap()), c, link).unwrap();
    let mut updates = session.observe();
    session.connect().unwrap();
    while updates.latest().reported.is_none() {
        updates.changed().await.unwrap();
    }
    assert!(updates.latest().can_query_state);
    assert_eq!(updates.latest().reported.unwrap().look, parsed);
    assert!(
        !trace
            .snapshot()
            .iter()
            .any(|r| matches!(r.action, Action::Write(..))),
        "no speculative writes on connect"
    );

    session.request_state().unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    let rx = session
        .try_send(
            OperationId(1),
            Command::Power(true),
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(rx.await.unwrap().outcome, Outcome::Sent);
    session.close();
    worker.await.unwrap();

    let writes: Vec<Vec<u8>> = trace
        .snapshot()
        .into_iter()
        .filter_map(|r| match r.action {
            Action::Write(_, bytes, _) => Some(bytes),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 2);
    verify_xor_frame(&writes[0], &[0xAA, 0x01]);
    verify_xor_frame(&writes[1], &[0x33, 0x01, 0x01]);
}
