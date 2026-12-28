// SPDX-License-Identifier: GPL-3.0-only

use lumalink::model::*;
use lumalink::protocol::fff0::{Encoder, Frame, WireCommand as W, WireError};

fn key(catalog: Catalog, kind: EffectKind, id: u16) -> EffectKey {
    EffectKey {
        driver: Driver::Fff0,
        catalog,
        kind,
        id,
    }
}

fn effect(key: EffectKey) -> Command {
    Command::Mode(Mode::Effect {
        key,
        speed: None,
        brightness: None,
    })
}

fn single(encoder: &Encoder, command: Command) -> Frame {
    let frames = encoder.encode(Output::Main, command).unwrap();
    assert_eq!(frames.len(), 1);
    frames[0]
}

#[test]
fn intro_only_changes_power_on_and_connect_is_silent() {
    assert!(Encoder::new("BLEDIM").is_none());
    for (name, on) in [
        ("elK-inTro-1", 0xff),
        ("ELK-BLEDOM", 1),
        ("MELK-OA21 A1", 1),
    ] {
        let enc = Encoder::new(name).unwrap();
        assert_eq!(enc.encode_wire(W::OnConnect), Ok(None));
        assert_eq!(
            enc.encode_wire(W::CustomEffect),
            Err(WireError::Unsupported)
        );
        assert_eq!(
            single(&enc, Command::Power(true)),
            [0x7e, 4, 4, on, 0, 1, 255, 0, 0xef]
        );
        assert_eq!(
            single(&enc, Command::Power(false)),
            [0x7e, 4, 4, 0, 0, 0, 255, 0, 0xef]
        );
    }
}

#[test]
fn direct_calls_round_clamp_and_handle_nonfinite_numbers_like_typescript() {
    let enc = Encoder::new("MELK-OWCT").unwrap();
    let frame = |call| enc.encode_wire(call).unwrap().unwrap();
    for (input, expected) in [
        (-1., 0),
        (0., 0),
        (0.5, 1),
        (49.5, 50),
        (99.49, 99),
        (100., 100),
        (999., 100),
        (f64::NAN, 0),
        (f64::INFINITY, 0),
        (f64::NEG_INFINITY, 0),
    ] {
        for call in [
            W::Brightness(input),
            W::Speed(input),
            W::SoundSensitivity(input),
        ] {
            assert_eq!(frame(call)[3], expected);
        }
        assert_eq!(frame(W::White(input))[4], expected);
    }
    assert_eq!(
        frame(W::Rgb(-1., 12.6, 300.)),
        [0x7e, 7, 5, 3, 0, 13, 255, 16, 0xef]
    );
    assert_eq!(
        frame(W::Rgb(f64::NAN, 254.5, f64::INFINITY)),
        [0x7e, 7, 5, 3, 0, 255, 0, 16, 0xef]
    );
    assert_eq!(
        frame(W::Cct(49.5, 50.5)),
        [0x7e, 6, 5, 2, 50, 51, 255, 8, 0xef]
    );
}

#[test]
fn domain_commands_keep_profile_limits_and_channel_order() {
    let oa = Encoder::new("MELK-OA21 A1").unwrap();
    let both = Encoder::new("MELK-OWCT").unwrap();
    let white = Command::Mode(Mode::White(Percent::FULL));
    let ct = Command::Mode(Mode::Ct(WhiteMix {
        warm: Percent::try_from(30).unwrap(),
    }));
    for (cmd, param) in [(white, Parameter::White), (ct, Parameter::Ct)] {
        assert_eq!(
            oa.encode(Output::Main, cmd),
            Err(ModelError::Unsupported(param))
        );
    }
    assert_eq!(
        both.encode(Output::Spi, ct),
        Err(ModelError::MissingOutput(Output::Spi))
    );
    assert_eq!(
        single(&both, white),
        [0x7e, 5, 5, 1, 100, 255, 255, 8, 0xef]
    );
    assert_eq!(single(&both, ct), [0x7e, 6, 5, 2, 30, 70, 255, 8, 0xef]);
    assert_eq!(
        single(&oa, Command::Brightness(Percent::try_from(25).unwrap())),
        [0x7e, 4, 1, 25, 255, 255, 255, 0, 0xef]
    );
    assert_eq!(
        single(
            &oa,
            Command::Mode(Mode::Rgb(Rgb::try_from([255, 112, 32]).unwrap()))
        ),
        [0x7e, 7, 5, 3, 255, 112, 32, 16, 0xef]
    );
    assert_eq!(
        single(&oa, Command::Speed(Percent::ZERO)),
        [0x7e, 4, 2, 0, 255, 255, 255, 0, 0xef]
    );
}

#[test]
fn microphone_sensitivity_and_eq_are_independent() {
    for (name, len) in [("MELK-OC", 7), ("ELK-BLEDOM", 5)] {
        let enc = Encoder::new(name).unwrap();
        assert_eq!(
            single(&enc, Command::Microphone(true)),
            [0x7e, 4, 7, 1, 255, 255, 255, 0, 0xef]
        );
        assert_eq!(
            single(&enc, Command::Sensitivity(Percent::FULL)),
            [0x7e, 4, 6, 100, 255, 255, 255, 0, 0xef]
        );
        for (id, m) in [(0, 128), (2, 130), (128, 128), (255, 255)] {
            let cmd = effect(key(enc.catalog(), EffectKind::Sound, id));
            assert_eq!(single(&enc, cmd), [0x7e, len, 3, m, 4, 255, 255, 0, 0xef]);
        }
    }
}

#[test]
fn same_id_cannot_cross_catalogs_or_replace_a_scene() {
    let melk = Encoder::new("MELK-OC").unwrap();
    let lotus = Encoder::new("XSL-Light").unwrap();
    let a = key(Catalog::Melk, EffectKind::Effect, 135);
    let b = key(Catalog::Lotus, EffectKind::Effect, 135);
    assert_eq!(
        single(&melk, effect(a)),
        [0x7e, 5, 3, 135, 6, 255, 255, 0, 0xef]
    );
    assert_eq!(
        single(&lotus, effect(b)),
        [0x7e, 5, 3, 135, 3, 255, 255, 0, 0xef]
    );
    for (enc, k) in [(&melk, b), (&lotus, a)] {
        assert_eq!(
            enc.encode(Output::Main, effect(k)),
            Err(ModelError::IncompatibleEffect(k))
        );
        assert_eq!(
            enc.encode_wire(W::Effect(k)),
            Err(WireError::InvalidEffect(k))
        );
    }
    assert_eq!(
        single(&melk, effect(key(Catalog::Melk, EffectKind::Effect, 5))),
        [0x7e, 5, 3, 5, 6, 255, 255, 0, 0xef]
    );
    assert_eq!(
        single(
            &melk,
            effect(key(Catalog::Melk, EffectKind::HardwareScene, 5))
        ),
        [0x7e, 5, 0x31, 5, 7, 255, 255, 1, 0xef]
    );
}

#[test]
fn speed_precedes_mode_and_invalid_ids_return_no_partial_plan() {
    let enc = Encoder::new("MELK-OC").unwrap();
    let cmd = |key| {
        Command::Mode(Mode::Effect {
            brightness: None,
            key,
            speed: Some(Percent::FULL),
        })
    };
    let fx = key(Catalog::Melk, EffectKind::Effect, 193);
    assert_eq!(
        enc.encode(Output::Main, cmd(fx)).unwrap(),
        [
            [0x7e, 4, 2, 100, 255, 255, 255, 0, 0xef],
            [0x7e, 5, 3, 193, 6, 255, 255, 0, 0xef]
        ]
    );
    for (name, kind, id) in [
        ("MELK-OC", EffectKind::Effect, 213),
        ("MELK-OC", EffectKind::HardwareScene, 0),
        ("MELK-OC", EffectKind::HardwareScene, 29),
        ("MELK-OC", EffectKind::Sound, 256),
        ("ELK-A", EffectKind::Effect, 127),
        ("ELK-A", EffectKind::Effect, 157),
        ("ELK-A", EffectKind::HardwareScene, 5),
        ("ELK-A", EffectKind::Effect, u16::MAX),
    ] {
        let e = Encoder::new(name).unwrap();
        let k = key(e.catalog(), kind, id);
        assert_eq!(
            e.encode(Output::Main, cmd(k)),
            Err(ModelError::IncompatibleEffect(k))
        );
    }
}
