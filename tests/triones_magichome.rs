// SPDX-License-Identifier: GPL-3.0-only

#[path = "support/mock.rs"]
#[allow(dead_code)]
mod mock;

use lumalink::{
    app::session::Session,
    model::{
        Binding, Candidate, Catalog, Command, DeviceId, Driver, EffectKey, EffectKind, Mode,
        Observation, OperationId, Outcome, Output, Percent, Phase, Rgb, SessionState, WhiteMix,
        gatt::{Attribute, Characteristic, Service, WriteMode},
    },
    protocol::{
        self, GattError, NameError, catalog,
        triones::{MAGICHOME_SERVICE, MAGICHOME_WRITE_CHAR, TRIONES_SERVICE, TRIONES_WRITE_CHAR},
    },
};
use mock::{Action, MockLink, Step, Trace};
use std::num::NonZeroU128;
use tokio::time::{Duration, Instant};

fn candidate(local: Option<&str>, system: Option<&str>) -> Candidate {
    Candidate {
        binding: Binding {
            adapter: "hci0".into(),
            peripheral: "dev-1".into(),
        },
        local_name: local.map(String::from),
        system_name: system.map(String::from),
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: Some(-65),
        source: Observation::Advertisement,
    }
}

#[test]
fn identifies_triones_and_magichome_and_rejects_cross_driver_conflicts() {
    for (name, expected_driver, expected_catalog) in [
        ("Triones-A1B2C3", Driver::Triones, Catalog::Triones),
        ("Triones+010203", Driver::Triones, Catalog::Triones),
        ("QHM-0011", Driver::Triones, Catalog::Triones),
        ("LEDBlue-99", Driver::Triones, Catalog::Triones),
        ("LEDnet001122", Driver::MagicHome, Catalog::MagicHome),
    ] {
        let c = candidate(Some(name), None);
        let m = protocol::identify(&c).expect(name);
        assert_eq!(m.driver, expected_driver);
        assert_eq!(m.profile.key.driver, expected_driver);
        let caps = &m.profile.outputs[&Output::Main];
        assert!(caps.power && caps.rgb && caps.white);
        assert!(!caps.ct && !caps.microphone && !caps.hardware_scenes);
        assert_eq!(caps.brightness, None);
        assert_eq!(caps.effects, Some(expected_catalog));
    }

    // Cross-driver conflicts must be rejected cleanly.
    assert_eq!(
        protocol::identify(&candidate(Some("MELK-OA21 A1"), Some("Triones-01"))),
        Err(NameError::Conflict)
    );
    assert_eq!(
        protocol::identify(&candidate(Some("Triones-01"), Some("LEDnet01"))),
        Err(NameError::Conflict)
    );
    assert_eq!(
        protocol::identify(&candidate(Some("LEDnet01"), Some("LEDnetWF010033C5C1F6"))),
        Err(NameError::Conflict)
    );
    // Unrelated BLEDIM stays unrecognized.
    assert_eq!(
        protocol::identify(&candidate(Some("BLEDIM"), None)),
        Err(NameError::Unrecognized)
    );
}

#[test]
fn gatt_verification_enforces_exact_service_and_characteristic() {
    let tc = candidate(Some("Triones-1234"), None);
    let mc = candidate(Some("LEDnetABCD"), None);
    let triones_match = protocol::identify(&tc).unwrap();
    let magichome_match = protocol::identify(&mc).unwrap();

    let triones_svc = vec![Service {
        uuid: TRIONES_SERVICE,
        characteristics: vec![Characteristic {
            uuid: TRIONES_WRITE_CHAR,
            write: true,
            write_without_response: true,
            notify: false,
        }],
    }];
    let magichome_svc = vec![Service {
        uuid: MAGICHOME_SERVICE,
        characteristics: vec![Characteristic {
            uuid: MAGICHOME_WRITE_CHAR,
            write: true,
            write_without_response: false,
            notify: false,
        }],
    }];

    let t = triones_match.verify_gatt(&triones_svc).unwrap();
    assert_eq!(t.label(), "FFD5 / FFD9");
    assert_eq!(t.mode, WriteMode::WithoutResponse);

    let m = magichome_match.verify_gatt(&magichome_svc).unwrap();
    assert_eq!(m.label(), "FFE5 / FFE9");
    assert_eq!(m.mode, WriteMode::WithResponse);

    // Swapped services must fail strictly with MissingService.
    assert_eq!(
        triones_match.verify_gatt(&magichome_svc),
        Err(GattError::MissingService)
    );
    assert_eq!(
        magichome_match.verify_gatt(&triones_svc),
        Err(GattError::MissingService)
    );
}

#[test]
fn encodes_triones_and_magichome_frames_and_rejects_unsupported() {
    for (driver, name, cat) in [
        (Driver::Triones, "Triones-01", Catalog::Triones),
        (Driver::MagicHome, "LEDnet01", Catalog::MagicHome),
    ] {
        let enc = protocol::encoder(driver, name).unwrap();
        assert_eq!(enc.driver(), driver);
        assert!(enc.init_frames().is_empty());

        assert_eq!(
            enc.encode(Output::Main, Command::Power(true)).unwrap()[0].as_slice(),
            &[0xCC, 0x23, 0x33]
        );
        assert_eq!(
            enc.encode(Output::Main, Command::Power(false)).unwrap()[0].as_slice(),
            &[0xCC, 0x24, 0x33]
        );
        assert_eq!(
            enc.encode(
                Output::Main,
                Command::Mode(Mode::Rgb(Rgb {
                    red: 0xFF,
                    green: 0x70,
                    blue: 0x20,
                })),
            )
            .unwrap()[0]
                .as_slice(),
            &[0x56, 0xFF, 0x70, 0x20, 0x00, 0xF0, 0xAA]
        );
        assert_eq!(
            enc.encode(Output::Main, Command::Mode(Mode::White(Percent::FULL)))
                .unwrap()[0]
                .as_slice(),
            &[0x56, 0x00, 0x00, 0x00, 0xFF, 0x0F, 0xAA]
        );
        assert_eq!(
            enc.encode(Output::Main, Command::Mode(Mode::White(Percent::ZERO)))
                .unwrap()[0]
                .as_slice(),
            &[0x56, 0x00, 0x00, 0x00, 0x00, 0x0F, 0xAA]
        );

        let entries = catalog::entries(cat);
        assert_eq!(entries.len(), 20);
        for entry in entries {
            let frames = enc
                .encode(
                    Output::Main,
                    Command::Mode(Mode::Effect {
                        brightness: None,
                        key: entry.key,
                        speed: None,
                    }),
                )
                .unwrap();
            assert_eq!(
                frames[0].as_slice(),
                &[0xBB, entry.key.id as u8, 0x10, 0x44]
            );
        }

        // Unsupported commands must be rejected cleanly.
        assert!(
            enc.encode(Output::Main, Command::Brightness(Percent::FULL))
                .is_err()
        );
        assert!(
            enc.encode(
                Output::Main,
                Command::Mode(Mode::Ct(WhiteMix {
                    warm: Percent::FULL
                }))
            )
            .is_err()
        );
        assert!(enc.encode(Output::Main, Command::Microphone(true)).is_err());
        // Cross-catalog effect key must be rejected.
        assert!(
            enc.encode(
                Output::Main,
                Command::Mode(Mode::Effect {
                    brightness: None,
                    key: EffectKey {
                        driver: Driver::Fff0,
                        catalog: Catalog::Melk,
                        kind: EffectKind::Effect,
                        id: 0x25,
                    },
                    speed: None,
                })
            )
            .is_err()
        );
    }
}

#[tokio::test]
async fn session_drives_triones_and_magichome_without_speculative_writes() {
    for (name, svc_uuid, char_uuid, expected_label) in [
        (
            "Triones-TEST",
            TRIONES_SERVICE,
            TRIONES_WRITE_CHAR,
            "FFD5 / FFD9",
        ),
        (
            "LEDnetTEST",
            MAGICHOME_SERVICE,
            MAGICHOME_WRITE_CHAR,
            "FFE5 / FFE9",
        ),
    ] {
        let trace = Trace::new();
        let c = candidate(Some(name), None);
        let gatt = vec![Service {
            uuid: svc_uuid,
            characteristics: vec![Characteristic {
                uuid: char_uuid,
                write: true,
                write_without_response: true,
                notify: false,
            }],
        }];
        let steps = [
            Phase::Connect,
            Phase::Discover,
            Phase::Write,
            Phase::Write,
            Phase::Disconnect,
        ]
        .into_iter()
        .map(|p| Step(p, Duration::ZERO, Ok(())));
        let link = MockLink::new(trace.clone(), c.binding.clone(), gatt, steps);
        let (session, worker) =
            Session::spawn(DeviceId(NonZeroU128::new(42).unwrap()), c, link).unwrap();
        let mut updates = session.observe();
        session.connect().unwrap();
        while updates.latest().state != SessionState::Ready {
            updates.changed().await.unwrap();
        }
        assert_eq!(
            updates.latest().gatt_target.unwrap().label(),
            expected_label
        );
        // Zero writes on connect.
        assert!(
            !trace
                .snapshot()
                .iter()
                .any(|r| matches!(r.action, Action::Write(..)))
        );

        let rx1 = session
            .try_send(
                OperationId(1),
                Command::Power(true),
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap();
        let rx2 = session
            .try_send(
                OperationId(2),
                Command::Mode(Mode::Rgb(Rgb {
                    red: 10,
                    green: 20,
                    blue: 30,
                })),
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(rx1.await.unwrap().outcome, Outcome::Sent);
        assert_eq!(rx2.await.unwrap().outcome, Outcome::Sent);

        session.close();
        worker.await.unwrap();

        let writes: Vec<_> = trace
            .snapshot()
            .into_iter()
            .filter_map(|r| match r.action {
                Action::Write(attr, bytes, mode) => Some((attr, bytes, mode)),
                _ => None,
            })
            .collect();
        assert_eq!(
            writes,
            vec![
                (
                    Attribute {
                        service: svc_uuid,
                        characteristic: char_uuid,
                    },
                    vec![0xCC, 0x23, 0x33],
                    WriteMode::WithoutResponse,
                ),
                (
                    Attribute {
                        service: svc_uuid,
                        characteristic: char_uuid,
                    },
                    vec![0x56, 10, 20, 30, 0x00, 0xF0, 0xAA],
                    WriteMode::WithoutResponse,
                ),
            ]
        );
    }
}

#[tokio::test]
async fn triones_and_magichome_effect_speed_and_gatt_notification_readback() {
    use lumalink::protocol::triones::{
        MAGICHOME_NOTIFY_CHAR, MAGICHOME_NOTIFY_SERVICE, TRIONES_NOTIFY_CHAR,
        TRIONES_NOTIFY_SERVICE,
    };

    for (driver, name, cat, svc_uuid, write_uuid, notify_svc, notify_char) in [
        (
            Driver::Triones,
            "Triones-SPEED",
            Catalog::Triones,
            TRIONES_SERVICE,
            TRIONES_WRITE_CHAR,
            TRIONES_NOTIFY_SERVICE,
            TRIONES_NOTIFY_CHAR,
        ),
        (
            Driver::MagicHome,
            "LEDnetSPEED",
            Catalog::MagicHome,
            MAGICHOME_SERVICE,
            MAGICHOME_WRITE_CHAR,
            MAGICHOME_NOTIFY_SERVICE,
            MAGICHOME_NOTIFY_CHAR,
        ),
    ] {
        let c = candidate(Some(name), None);
        let matched = protocol::identify(&c).unwrap();
        assert_eq!(matched.driver, driver);
        assert_eq!(
            matched.profile.outputs[&Output::Main].speed,
            Some(Percent::ZERO..=Percent::FULL)
        );
        let enc = matched.encoder().unwrap();
        // Standalone Command::Speed is rejected; combined Mode::Effect speed is encoded.
        assert!(
            enc.encode(Output::Main, Command::Speed(Percent::FULL))
                .is_err()
        );
        let key = catalog::entries(cat)[0].key;
        for (pct, expected_byte) in [(0, 31u8), (50, 16u8), (100, 1u8)] {
            let frames = enc
                .encode(
                    Output::Main,
                    Command::Mode(Mode::Effect {
                        key,
                        speed: Some(Percent::try_from(pct).unwrap()),
                        brightness: None,
                    }),
                )
                .unwrap();
            assert_eq!(
                frames[0].as_slice(),
                &[0xBB, key.id as u8, expected_byte, 0x44]
            );
        }

        // Verify state query frame and 12-byte status notification parsing.
        assert_eq!(
            enc.state_query_frame().unwrap().as_slice(),
            &[0xEF, 0x01, 0x77]
        );
        let notify_attr = Attribute {
            service: notify_svc,
            characteristic: notify_char,
        };
        let status_rgb = [
            0x66, 0x01, 0x23, 0x41, 0x21, 0x10, 0xAA, 0xBB, 0xCC, 0x00, 0x01, 0x99,
        ];
        let parsed = enc.parse_notification(notify_attr, &status_rgb).unwrap();
        assert_eq!(parsed.power, Some(true));
        assert_eq!(
            parsed.mode,
            Some(Mode::Rgb(Rgb {
                red: 0xAA,
                green: 0xBB,
                blue: 0xCC,
            }))
        );
        assert_eq!(
            enc.parse_notification(notify_attr, &[0x66, 0x01, 0x23]),
            None
        );

        let gatt = vec![
            Service {
                uuid: svc_uuid,
                characteristics: vec![Characteristic {
                    uuid: write_uuid,
                    write: true,
                    write_without_response: true,
                    notify: false,
                }],
            },
            Service {
                uuid: notify_svc,
                characteristics: vec![Characteristic {
                    uuid: notify_char,
                    write: false,
                    write_without_response: false,
                    notify: true,
                }],
            },
        ];
        let target = matched.verify_gatt(&gatt).unwrap();
        assert_eq!(target.notify, Some(notify_attr));

        let trace = Trace::new();
        let steps = [
            Phase::Connect,
            Phase::Discover,
            Phase::Subscribe,
            Phase::Write,
            Phase::Disconnect,
        ]
        .into_iter()
        .map(|p| Step(p, Duration::ZERO, Ok(())));
        let mut link = MockLink::new(trace.clone(), c.binding.clone(), gatt, steps);
        link.notifications
            .push_back((Duration::from_millis(5), status_rgb.to_vec()));
        let (session, worker) =
            Session::spawn(DeviceId(NonZeroU128::new(43).unwrap()), c, link).unwrap();
        let mut updates = session.observe();
        session.connect().unwrap();
        while updates.latest().reported.is_none() {
            updates.changed().await.unwrap();
        }
        assert!(updates.latest().can_query_state);
        assert_eq!(updates.latest().reported.unwrap().look, parsed);
        session.request_state().unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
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
        assert_eq!(writes, vec![vec![0xEF, 0x01, 0x77]]);
    }
}
