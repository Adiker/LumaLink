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
        self, GattError, NameError, catalog, fff0,
        lednetwf::{self, NOTIFY_CHAR, SERVICE, WRITE_CHAR},
        triones::{MAGICHOME_SERVICE, MAGICHOME_WRITE_CHAR},
    },
};
use mock::{Action, MockLink, Step, Trace};
use std::num::NonZeroU128;
use tokio::time::{Duration, Instant};

fn candidate(local: Option<&str>, system: Option<&str>) -> Candidate {
    Candidate {
        binding: Binding {
            adapter: "hci0".into(),
            peripheral: "dev_B4_E8_42_C5_C1_F7".into(),
        },
        local_name: local.map(String::from),
        system_name: system.map(String::from),
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: Some(-50),
        source: Observation::Advertisement,
    }
}

fn verify_transport_frame(frame: &[u8], expected_seq: u8, expected_raw: &[u8]) {
    assert_eq!(frame.len(), 8 + expected_raw.len(), "wrapped frame length");
    assert_eq!(frame[0], 0x00, "header flags");
    assert_eq!(frame[1], expected_seq, "sequence counter");
    assert_eq!(frame[2], 0x80, "frag control hi");
    assert_eq!(frame[3], 0x00, "frag control lo");
    let raw_len = expected_raw.len() as u16;
    assert_eq!(frame[4], (raw_len >> 8) as u8, "payload len hi");
    assert_eq!(frame[5], raw_len as u8, "payload len lo");
    assert_eq!(frame[6], (raw_len + 1) as u8, "payload len + 1");
    assert_eq!(frame[7], 0x0B, "cmd family (no response)");
    assert_eq!(&frame[8..], expected_raw, "raw payload");
    let cks = expected_raw[..expected_raw.len() - 1]
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    assert_eq!(
        *expected_raw.last().unwrap(),
        cks,
        "raw payload trailing checksum"
    );
}

#[test]
fn parses_product_ids_and_identifies_lednetwf_variants() {
    assert_eq!(
        lednetwf::parse_product_id("LEDnetWF010033C5C1F6"),
        Some(0x0033)
    );
    assert_eq!(
        lednetwf::parse_product_id("LEDnetWF010033C5C1F6\0\0"),
        Some(0x0033)
    );
    assert_eq!(
        lednetwf::parse_product_id("lednetwf020035aabbcc"),
        Some(0x0035)
    );
    assert_eq!(lednetwf::parse_product_id("LEDnetWF010203"), None);
    assert_eq!(lednetwf::parse_product_id("LEDnet001122"), None);

    // Target hardware: LEDnetWF010033C5C1F6 (product 0x33 = Ctrl_Mini_RGB)
    let c33 = candidate(Some("LEDnetWF010033C5C1F6"), None);
    let m33 = protocol::identify(&c33).expect("should match LednetWf");
    assert_eq!(m33.driver, Driver::LednetWf);
    assert_eq!(protocol::driver_name(m33.driver), "lednetwf");
    assert_eq!(m33.profile.key.variant, "lednetwf_rgb");
    let caps33 = &m33.profile.outputs[&Output::Main];
    assert!(caps33.power && caps33.rgb);
    assert!(!caps33.white && !caps33.ct && !caps33.microphone && !caps33.hardware_scenes);
    assert_eq!(caps33.brightness, None);
    assert_eq!(caps33.effects, Some(Catalog::LednetWf));

    // RGBW controller (0x06 = Ctrl_Mini_RGBW)
    let c06 = candidate(Some("LEDnetWF010006AABBCC"), None);
    let m06 = protocol::identify(&c06).unwrap();
    assert_eq!(m06.profile.key.variant, "lednetwf_rgbw");
    let caps06 = &m06.profile.outputs[&Output::Main];
    assert!(caps06.power && caps06.rgb && caps06.white && !caps06.ct);

    // RGBCW bulb (0x35 = Bulb_RGBCW_R120)
    let c35 = candidate(Some("LEDnetWF020035112233"), None);
    let m35 = protocol::identify(&c35).unwrap();
    assert_eq!(m35.profile.key.variant, "lednetwf_rgbcw");
    let caps35 = &m35.profile.outputs[&Output::Main];
    assert!(caps35.power && caps35.rgb && caps35.white && caps35.ct);

    // Short/unknown LEDnetWF name falls back to conservative RGB profile.
    let cshort = candidate(Some("LEDnetWF010203"), None);
    let mshort = protocol::identify(&cshort).unwrap();
    assert_eq!(mshort.driver, Driver::LednetWf);
    assert_eq!(mshort.profile.key.variant, "lednetwf_rgb");

    // Cross-driver and intra-driver profile conflicts must be rejected.
    assert_eq!(
        protocol::identify(&candidate(
            Some("LEDnetWF010033C5C1F6"),
            Some("LEDnet001122")
        )),
        Err(NameError::Conflict)
    );
    assert_eq!(
        protocol::identify(&candidate(
            Some("LEDnetWF010033C5C1F6"),
            Some("MELK-OA21 A1")
        )),
        Err(NameError::Conflict)
    );
    assert_eq!(
        protocol::identify(&candidate(
            Some("LEDnetWF010033C5C1F6"),
            Some("LEDnetWF020035112233")
        )),
        Err(NameError::Conflict)
    );
}

#[test]
fn gatt_verification_enforces_ffff_ff01_and_optional_ff02_notify() {
    let c = candidate(Some("LEDnetWF010033C5C1F6"), None);
    let matched = protocol::identify(&c).unwrap();

    // Full LEDnetWF service with write-without-response FF01 and notify FF02.
    let full_svc = vec![Service {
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
    let target = matched.verify_gatt(&full_svc).unwrap();
    assert_eq!(target.label(), "FFFF / FF01");
    assert_eq!(target.mode, WriteMode::WithoutResponse);
    assert_eq!(
        target.notify,
        Some(Attribute {
            service: SERVICE,
            characteristic: NOTIFY_CHAR,
        })
    );

    // Fallback to WriteWithResponse when WithoutResponse is absent, and notify=None when FF02 absent.
    let write_only_svc = vec![Service {
        uuid: SERVICE,
        characteristics: vec![Characteristic {
            uuid: WRITE_CHAR,
            write: true,
            write_without_response: false,
            notify: false,
        }],
    }];
    let target2 = matched.verify_gatt(&write_only_svc).unwrap();
    assert_eq!(target2.mode, WriteMode::WithResponse);
    assert_eq!(target2.notify, None);

    // Error cases.
    let not_writable = vec![Service {
        uuid: SERVICE,
        characteristics: vec![Characteristic {
            uuid: WRITE_CHAR,
            write: false,
            write_without_response: false,
            notify: true,
        }],
    }];
    assert_eq!(
        matched.verify_gatt(&not_writable),
        Err(GattError::NotWritable)
    );

    let wrong_parent = vec![Service {
        uuid: MAGICHOME_SERVICE,
        characteristics: vec![Characteristic {
            uuid: WRITE_CHAR,
            write: true,
            write_without_response: true,
            notify: false,
        }],
    }];
    assert_eq!(
        matched.verify_gatt(&wrong_parent),
        Err(GattError::WrongParent)
    );

    let missing_char = vec![Service {
        uuid: SERVICE,
        characteristics: vec![Characteristic {
            uuid: NOTIFY_CHAR,
            write: false,
            write_without_response: false,
            notify: true,
        }],
    }];
    assert_eq!(
        matched.verify_gatt(&missing_char),
        Err(GattError::MissingCharacteristic)
    );

    // Legacy MagicHome (FFE5/FFE9) and fff0 (FFF0/FFF3) must be rejected with MissingService.
    let legacy_mh = vec![Service {
        uuid: MAGICHOME_SERVICE,
        characteristics: vec![Characteristic {
            uuid: MAGICHOME_WRITE_CHAR,
            write: true,
            write_without_response: true,
            notify: false,
        }],
    }];
    assert_eq!(
        matched.verify_gatt(&legacy_mh),
        Err(GattError::MissingService)
    );

    let fff0_svc = vec![Service {
        uuid: fff0::SERVICE,
        characteristics: vec![Characteristic {
            uuid: fff0::WRITE_CHAR,
            write: true,
            write_without_response: true,
            notify: false,
        }],
    }];
    assert_eq!(
        matched.verify_gatt(&fff0_svc),
        Err(GattError::MissingService)
    );
}

#[test]
fn encodes_lednetwf_0x33_frames_and_rejects_unsupported() {
    let enc = protocol::encoder(Driver::LednetWf, "LEDnetWF010033C5C1F6").unwrap();
    assert_eq!(enc.driver(), Driver::LednetWf);
    assert!(enc.init_frames().is_empty());

    // seq=0: Power ON
    let on = enc.encode(Output::Main, Command::Power(true)).unwrap();
    assert_eq!(on.len(), 1);
    verify_transport_frame(on[0].as_slice(), 0, &[0x71, 0x23, 0x0F, 0xA3]);

    // seq=1: Power OFF
    let off = enc.encode(Output::Main, Command::Power(false)).unwrap();
    verify_transport_frame(off[0].as_slice(), 1, &[0x71, 0x24, 0x0F, 0xA4]);

    // seq=2: RGB (0x31 FF 70 20 00 00 0F cks)
    // cks = (0x31 + 0xFF + 0x70 + 0x20 + 0x0F) & 0xFF = 0xCF
    let rgb = enc
        .encode(
            Output::Main,
            Command::Mode(Mode::Rgb(Rgb {
                red: 0xFF,
                green: 0x70,
                blue: 0x20,
            })),
        )
        .unwrap();
    verify_transport_frame(
        rgb[0].as_slice(),
        2,
        &[0x31, 0xFF, 0x70, 0x20, 0x00, 0x00, 0x0F, 0xCF],
    );

    // All 20 SIMPLE effects (0x25..=0x38) use 0x38 format on 0x33 with brightness=100 (0x64).
    let entries = catalog::entries(Catalog::LednetWf);
    assert_eq!(entries.len(), 20);
    for (idx, entry) in entries.iter().enumerate() {
        let frames = enc
            .encode(
                Output::Main,
                Command::Mode(Mode::Effect {
                    brightness: None,
                    key: entry.key,
                    speed: None, // default 50% -> inverted speed 16 (0x10)
                }),
            )
            .unwrap();
        let id = entry.key.id as u8;
        let cks = 0x38u8
            .wrapping_add(id)
            .wrapping_add(0x10)
            .wrapping_add(0x64);
        verify_transport_frame(
            frames[0].as_slice(),
            (3 + idx) as u8,
            &[0x38, id, 0x10, 0x64, cks],
        );
    }

    // Unsupported commands on 0x33 (RGB-only, no standalone speed/brightness) must be rejected cleanly.
    assert!(
        enc.encode(Output::Main, Command::Mode(Mode::White(Percent::FULL)))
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
    assert!(
        enc.encode(Output::Main, Command::Brightness(Percent::FULL))
            .is_err()
    );
    assert!(
        enc.encode(Output::Main, Command::Speed(Percent::FULL))
            .is_err()
    );
    assert!(enc.encode(Output::Main, Command::Microphone(true)).is_err());
    assert!(
        enc.encode(Output::Main, Command::Sensitivity(Percent::FULL))
            .is_err()
    );

    // Cross-catalog effect key must be rejected.
    assert!(
        enc.encode(
            Output::Main,
            Command::Mode(Mode::Effect {
                brightness: None,
                key: EffectKey {
                    driver: Driver::MagicHome,
                    catalog: Catalog::MagicHome,
                    kind: EffectKind::Effect,
                    id: 0x25,
                },
                speed: None,
            })
        )
        .is_err()
    );
}

#[test]
fn encodes_lednetwf_rgbcw_white_ct_and_0x61_effects() {
    let enc = protocol::encoder(Driver::LednetWf, "LEDnetWF020035112233").unwrap();

    // seq=0: White 100% -> WW=0xFF, CW=0x00, mode=0x0F, persist=0x0F
    let white = enc
        .encode(Output::Main, Command::Mode(Mode::White(Percent::FULL)))
        .unwrap();
    let w_cks = 0x31u8
        .wrapping_add(0xFF)
        .wrapping_add(0x0F)
        .wrapping_add(0x0F);
    verify_transport_frame(
        white[0].as_slice(),
        0,
        &[0x31, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x0F, 0x0F, w_cks],
    );

    // seq=1: CT warm=40% (102=0x66), cool=60% (153=0x99)
    let ct = enc
        .encode(
            Output::Main,
            Command::Mode(Mode::Ct(WhiteMix {
                warm: Percent::try_from(40).unwrap(),
            })),
        )
        .unwrap();
    let ct_cks = 0x31u8
        .wrapping_add(0x66)
        .wrapping_add(0x99)
        .wrapping_add(0x0F)
        .wrapping_add(0x0F);
    verify_transport_frame(
        ct[0].as_slice(),
        1,
        &[0x31, 0x00, 0x00, 0x00, 0x66, 0x99, 0x0F, 0x0F, ct_cks],
    );

    // seq=2: Effect on 0x35 uses 0x61 format [0x61, id, speed, 0x0F, cks]
    let fx = enc
        .encode(
            Output::Main,
            Command::Mode(Mode::Effect {
                brightness: None,
                key: catalog::entries(Catalog::LednetWf)[0].key,
                speed: None,
            }),
        )
        .unwrap();
    let fx_cks = 0x61u8
        .wrapping_add(0x25)
        .wrapping_add(0x10)
        .wrapping_add(0x0F);
    verify_transport_frame(fx[0].as_slice(), 2, &[0x61, 0x25, 0x10, 0x0F, fx_cks]);
}

#[tokio::test]
async fn session_drives_lednetwf_0x33_with_notify_subscribe_and_no_speculative_writes() {
    let trace = Trace::new();
    let c = candidate(Some("LEDnetWF010033C5C1F6"), None);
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
        Phase::Write,
        Phase::Write,
        Phase::Disconnect,
    ]
    .into_iter()
    .map(|p| Step(p, Duration::ZERO, Ok(())));

    let link = MockLink::new(trace.clone(), c.binding.clone(), gatt, steps);
    let (session, worker) =
        Session::spawn(DeviceId(NonZeroU128::new(51).unwrap()), c, link).unwrap();
    let mut updates = session.observe();
    session.connect().unwrap();
    while updates.latest().state != SessionState::Ready {
        updates.changed().await.unwrap();
    }

    let status = updates.latest();
    assert_eq!(status.gatt_target.unwrap().label(), "FFFF / FF01");
    assert_eq!(status.write_mode, Some(WriteMode::WithoutResponse));

    // Subscribed to FF02 and performed zero speculative writes before any command.
    let pre_cmd = trace.snapshot();
    assert!(pre_cmd.iter().any(|r| {
        r.action
            == Action::Subscribe(Attribute {
                service: SERVICE,
                characteristic: NOTIFY_CHAR,
            })
    }));
    assert!(
        !pre_cmd
            .iter()
            .any(|r| matches!(r.action, Action::Write(..)))
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    // Unsupported live controls must fail before any write or sequence advance.
    for (id, command) in [
        Command::Brightness(Percent::try_from(50).unwrap()),
        Command::Sensitivity(Percent::try_from(100).unwrap()),
        Command::Microphone(true),
        Command::Mode(Mode::Effect {
            brightness: None,
            key: catalog::entries(Catalog::Melk)[0].key,
            speed: None,
        }),
    ]
    .into_iter()
    .enumerate()
    {
        let receipt = session
            .try_send(OperationId(100 + id as u64), command, deadline)
            .unwrap();
        assert!(matches!(
            receipt.await.unwrap().outcome,
            Outcome::Failed(lumalink::model::OperationError::Invalid(_))
        ));
    }
    assert!(
        !trace
            .snapshot()
            .iter()
            .any(|r| matches!(r.action, Action::Write(..)))
    );
    let rx_on = session
        .try_send(OperationId(1), Command::Power(true), deadline)
        .unwrap();
    let rx_rgb = session
        .try_send(
            OperationId(2),
            Command::Mode(Mode::Rgb(Rgb {
                red: 10,
                green: 20,
                blue: 30,
            })),
            deadline,
        )
        .unwrap();
    let rx_fx = session
        .try_send(
            OperationId(3),
            Command::Mode(Mode::Effect {
                brightness: None,
                key: catalog::entries(Catalog::LednetWf)[0].key,
                speed: None,
            }),
            deadline,
        )
        .unwrap();
    let rx_off = session
        .try_send(OperationId(4), Command::Power(false), deadline)
        .unwrap();

    assert_eq!(rx_on.await.unwrap().outcome, Outcome::Sent);
    assert_eq!(rx_rgb.await.unwrap().outcome, Outcome::Sent);
    assert_eq!(rx_fx.await.unwrap().outcome, Outcome::Sent);
    assert_eq!(rx_off.await.unwrap().outcome, Outcome::Sent);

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
    assert_eq!(writes.len(), 4);
    for (attr, _, mode) in &writes {
        assert_eq!(
            *attr,
            Attribute {
                service: SERVICE,
                characteristic: WRITE_CHAR,
            }
        );
        assert_eq!(*mode, WriteMode::WithoutResponse);
    }
    verify_transport_frame(&writes[0].1, 0, &[0x71, 0x23, 0x0F, 0xA3]);
    let rgb_cks = 0x31u8
        .wrapping_add(10)
        .wrapping_add(20)
        .wrapping_add(30)
        .wrapping_add(0x0F);
    verify_transport_frame(
        &writes[1].1,
        1,
        &[0x31, 10, 20, 30, 0x00, 0x00, 0x0F, rgb_cks],
    );
    let fx_cks = 0x38u8
        .wrapping_add(0x25)
        .wrapping_add(0x10)
        .wrapping_add(0x64);
    verify_transport_frame(&writes[2].1, 2, &[0x38, 0x25, 0x10, 0x64, fx_cks]);
    verify_transport_frame(&writes[3].1, 3, &[0x71, 0x24, 0x0F, 0xA4]);
}

#[test]
fn compact_frames_are_specific_to_product_0033() {
    let color = Command::Mode(Mode::Rgb(Rgb {
        red: 37,
        green: 13,
        blue: 160,
    }));
    let mini = protocol::encoder(Driver::LednetWf, "LEDnetWF010033C5C1F6").unwrap();
    // Replay the first RGB request from the affected controller.
    verify_transport_frame(
        mini.encode(Output::Main, color).unwrap()[0].as_slice(),
        0,
        &[0x31, 0x25, 0x0D, 0xA0, 0, 0, 0x0F, 0x12],
    );
    for name in ["LEDnetWF01003CC5C1F6", "LEDnetWF010007C5C1F6", "LEDnetWF"] {
        let enc = protocol::encoder(Driver::LednetWf, name).unwrap();
        verify_transport_frame(
            enc.encode(Output::Main, color).unwrap()[0].as_slice(),
            0,
            &[0x31, 0x25, 0x0D, 0xA0, 0, 0, 0xF0, 0x0F, 0x02],
        );
        verify_transport_frame(
            enc.encode(Output::Main, Command::Power(true)).unwrap()[0].as_slice(),
            1,
            &[0x3B, 0x23, 0, 0, 0, 0, 0, 0, 0, 0x32, 0, 0, 0x90],
        );
    }
}

#[test]
fn effect_parameters_are_encoded_together_and_rejected_before_sequence_advance() {
    for (product, opcode) in [
        (0x33, 0x38),
        (0x08, 0x38),
        (0x3c, 0x38),
        (0x54, 0x38),
        (0x5b, 0x38),
        (0x35, 0x61),
        (0x06, 0x61),
        (0x10, 0x61),
        (0x1a, 0x61),
        (0x1b, 0x61),
        (0x29, 0x61),
    ] {
        let name = format!("LEDnetWF01{product:04X}AABBCC");
        let enc = lednetwf::Encoder::new(&name).unwrap();
        let effect = |speed, brightness| {
            Command::Mode(Mode::Effect {
                key: catalog::entries(Catalog::LednetWf)[1].key,
                speed: Some(speed),
                brightness,
            })
        };
        let level = Percent::try_from(43).unwrap();
        assert!(
            enc.encode(Output::Main, effect(Percent::FULL, Some(Percent::ZERO)))
                .is_err()
        );
        if opcode == 0x61 {
            assert!(
                enc.encode(Output::Main, effect(Percent::FULL, Some(level)))
                    .is_err()
            );
        }
        for (seq, (pct, byte)) in [(0, 31), (50, 16), (80, 7), (100, 1)]
            .into_iter()
            .enumerate()
        {
            let frames = enc
                .encode(
                    Output::Main,
                    effect(
                        Percent::try_from(pct).unwrap(),
                        (opcode == 0x38).then_some(level),
                    ),
                )
                .unwrap();
            let value = if opcode == 0x38 { 43 } else { 15 };
            assert_eq!(frames.len(), 1);
            verify_transport_frame(
                frames[0].as_slice(),
                seq as u8,
                &[opcode, 0x26, byte, value, opcode + 0x26 + byte + value],
            );
        }
    }
}

#[test]
fn full_name_and_model_specific_controls() {
    let c = candidate(Some("LEDnetWF"), Some("LEDnetWF010008AABBCC"));
    let matched = protocol::identify(&c).unwrap();
    assert_eq!(matched.name, c.system_name.as_deref().unwrap());
    let enc = matched.encoder().unwrap();
    for (seq, (cmd, raw)) in [
        (
            Command::Sensitivity(Percent::try_from(33).unwrap()),
            vec![0x73, 1, 33, 15, 0xa4],
        ),
        (Command::Microphone(false), vec![0x73, 0, 50, 15, 0xb4]),
        (
            Command::Brightness(Percent::FULL),
            vec![0x3b, 1, 0, 0, 100, 0, 100, 0, 0, 0, 0, 0, 4],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        verify_transport_frame(
            enc.encode(Output::Main, cmd).unwrap()[0].as_slice(),
            seq as u8,
            &raw,
        );
    }
    let mini = lednetwf::Encoder::new("LEDnetWF010033AABBCC").unwrap();
    for (i, entry) in catalog::CANDLES.iter().enumerate() {
        let cmd = Command::Mode(Mode::Effect {
            key: entry.key,
            speed: Some(Percent::FULL),
            brightness: None,
        });
        assert!(mini.encode(Output::Main, cmd).is_err());
        let frames = enc.encode(Output::Main, cmd).unwrap();
        let extent = i as u8 + 1;
        verify_transport_frame(
            frames[0].as_slice(),
            3 + i as u8,
            &[0x39, 0xd1, 255, 96, 12, 1, 100, extent, 0xda + extent],
        );
    }
    assert!(
        enc.encode(Output::Main, Command::Sensitivity(Percent::ZERO))
            .is_err()
    );
}

#[tokio::test]
async fn lednetwf_notification_readback_and_on_demand_state_query() {
    let enc = protocol::encoder(Driver::LednetWf, "LEDnetWF010033C5C1F6").unwrap();
    let q = enc.state_query_frame().expect("lednetwf supports query");
    verify_transport_frame(q.as_slice(), 0, &[0x81, 0x8A, 0x8B, 0x96]);

    // Build a valid 14-byte 0x81 status payload: power ON, static RGB (#112233).
    let mut raw = [
        0x81, 0x33, 0x23, 0x61, 0x00, 0x10, 0x11, 0x22, 0x33, 0x00, 0x01, 0x00, 0x00, 0x00,
    ];
    raw[13] = raw[..13].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    let mut wrapped = vec![0x00, 0x01, 0x80, 0x00, 0x00, 14, 15, 0x0B];
    wrapped.extend_from_slice(&raw);

    let notify_attr = Attribute {
        service: SERVICE,
        characteristic: NOTIFY_CHAR,
    };
    let parsed = enc
        .parse_notification(notify_attr, &wrapped)
        .expect("valid wrapped notification");
    assert_eq!(parsed.power, Some(true));
    assert_eq!(
        parsed.mode,
        Some(Mode::Rgb(Rgb {
            red: 0x11,
            green: 0x22,
            blue: 0x33,
        }))
    );
    // Raw 14-byte packet is also accepted, whereas corrupted checksum is rejected.
    assert_eq!(enc.parse_notification(notify_attr, &raw), Some(parsed));
    let mut bad = raw;
    bad[13] ^= 0xFF;
    assert_eq!(enc.parse_notification(notify_attr, &bad), None);

    // Full session: passive notification updates reported state without speculative writes,
    // and request_state() dispatches the read-only query frame on demand.
    let trace = Trace::new();
    let c = candidate(Some("LEDnetWF010033C5C1F6"), None);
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
        Phase::Disconnect,
    ]
    .into_iter()
    .map(|p| Step(p, Duration::ZERO, Ok(())));
    let mut link = MockLink::new(trace.clone(), c.binding.clone(), gatt, steps);
    link.notifications
        .push_back((Duration::from_millis(5), wrapped));

    let (session, worker) =
        Session::spawn(DeviceId(NonZeroU128::new(52).unwrap()), c, link).unwrap();
    let mut updates = session.observe();
    session.connect().unwrap();
    while updates.latest().state != SessionState::Ready {
        updates.changed().await.unwrap();
    }
    assert!(updates.latest().can_query_state);
    // Wait for passive notification to populate `reported`.
    while updates.latest().reported.is_none() {
        updates.changed().await.unwrap();
    }
    assert_eq!(updates.latest().reported.unwrap().look, parsed);
    assert!(
        !trace
            .snapshot()
            .iter()
            .any(|r| matches!(r.action, Action::Write(..))),
        "passive readback must not write before request_state()"
    );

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
    assert_eq!(writes.len(), 1);
    verify_transport_frame(&writes[0], 0, &[0x81, 0x8A, 0x8B, 0x96]);
}
