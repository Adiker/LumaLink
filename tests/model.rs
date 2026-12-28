// SPDX-License-Identifier: GPL-3.0-only

use lumalink::model::*;
use std::collections::BTreeMap;
use std::num::{NonZeroU8, NonZeroU128};

fn id(n: u128) -> NonZeroU128 {
    NonZeroU128::new(n).unwrap()
}

fn endpoint(n: u128) -> EndpointId {
    EndpointId {
        device: DeviceId(id(n)),
        output: Output::Main,
    }
}

fn record(n: u128) -> DeviceRecord {
    let mut device = DeviceRecord::new(DeviceId(id(n)), "Biurko".into());
    device.last_ble_name = Some("MELK-OA21 A1".into());
    device.binding = Some(Binding {
        adapter: "local".into(),
        peripheral: format!("peripheral-{n}"),
    });
    device
}

fn percent(n: i32) -> Percent {
    Percent::try_from(n).unwrap()
}

fn rgb() -> Mode {
    Mode::Rgb(Rgb::try_from([255, 112, 32]).unwrap())
}

fn key() -> EffectKey {
    EffectKey {
        driver: Driver::Fff0,
        catalog: Catalog::Melk,
        kind: EffectKind::Effect,
        id: 49,
    }
}

// A synthetic output with deliberately narrow limits, not a discovery rule.
fn profile() -> Profile {
    let caps = Capabilities {
        power: true,
        rgb: true,
        brightness: Some(percent(5)..=percent(90)),
        effects: Some(Catalog::Melk),
        speed: Some(percent(1)..=percent(80)),
        ..Default::default()
    };
    Profile {
        key: ProfileKey {
            driver: Driver::Fff0,
            variant: "test".into(),
        },
        verification: Verification::Experimental,
        outputs: BTreeMap::from([
            (Output::Main, caps),
            (
                Output::Spi,
                Capabilities {
                    ct: true,
                    white: true,
                    ..Default::default()
                },
            ),
        ]),
    }
}

#[test]
fn percent_rejects_out_of_range_values_without_wrapping() {
    for invalid in [i32::MIN, -1, 101, 256, i32::MAX] {
        assert_eq!(
            Percent::try_from(invalid),
            Err(ModelError::InvalidPercent(invalid))
        );
    }
    for value in 0..=100 {
        let mix = WhiteMix {
            warm: percent(value),
        };
        assert_eq!(i32::from(mix.warm.value()), value);
        assert_eq!(i32::from(mix.cool().value()), 100 - value);
    }
}

#[test]
fn every_rgb_channel_accepts_both_limits_and_rejects_overflow() {
    for index in 0..3 {
        for value in [-1, 0, 255, 256] {
            let mut input = [0; 3];
            input[index] = value;
            if (0..=255).contains(&value) {
                let rgb = Rgb::try_from(input).unwrap();
                assert_eq!([rgb.red, rgb.green, rgb.blue].map(i32::from), input);
            } else {
                assert_eq!(Rgb::try_from(input), Err(ModelError::InvalidChannel(value)));
            }
        }
    }
}

#[test]
fn renaming_and_rebinding_preserve_endpoint_references() {
    let mut device = record(1);
    let target = EndpointId {
        device: device.id(),
        output: Output::Main,
    };
    let group = Group::new(GroupId(id(8)), "Pokój".into(), [target]);
    device.alias = "Monitor".into();
    device.last_ble_name = None;
    device.binding = None;
    assert_eq!(device.id(), target.device);
    device.binding = record(2).binding;
    assert_eq!(group.members()[0].device, device.id());
    assert_eq!(
        DeviceId(NonZeroU128::new(device.id().0.get()).unwrap()),
        target.device
    );
}

#[test]
fn identical_names_keep_independent_devices_and_outputs() {
    let (a, b) = (record(1), record(2));
    assert_eq!(a.alias, b.alias);
    assert_eq!(a.last_ble_name, b.last_ble_name);
    let main = EndpointId {
        device: a.id(),
        output: Output::Main,
    };
    let other = EndpointId {
        device: b.id(),
        ..main
    };
    let channel = EndpointId {
        output: Output::Channel(NonZeroU8::MIN),
        ..main
    };
    let mut states = BTreeMap::from([
        (main, OutputState::default()),
        (other, OutputState::default()),
        (channel, OutputState::default()),
    ]);
    states.get_mut(&main).unwrap().selected.mode = Some(rgb());
    assert_eq!(states.len(), 3);
    assert_eq!(states[&other].selected, Look::default());
    assert_eq!(states[&channel].selected, Look::default());
}

#[test]
fn changing_mode_replaces_previous_parameters_but_preserves_brightness() {
    let mut look = Look {
        brightness: Some(Percent::ZERO),
        ..Default::default()
    };
    assert_ne!(look, Look::default());
    for mode in [
        rgb(),
        Mode::White(percent(70)),
        Mode::Ct(WhiteMix { warm: percent(30) }),
        Mode::Effect {
            brightness: None,
            key: key(),
            speed: Some(percent(45)),
        },
        rgb(),
    ] {
        look.mode = Some(mode);
        assert_eq!(
            look,
            Look {
                power: None,
                brightness: Some(Percent::ZERO),
                mode: Some(mode)
            }
        );
    }
}

#[test]
fn profile_limits_apply_to_commands_and_scene_values() {
    let p = profile();
    for n in 0..=100 {
        let value = percent(n);
        let mode = Mode::Effect {
            brightness: None,
            key: key(),
            speed: Some(value),
        };
        for (command, look, valid, param) in [
            (
                Command::Brightness(value),
                Look {
                    brightness: Some(value),
                    ..Default::default()
                },
                (5..=90).contains(&n),
                Parameter::Brightness,
            ),
            (
                Command::Speed(value),
                Look {
                    mode: Some(mode),
                    ..Default::default()
                },
                (1..=80).contains(&n),
                Parameter::Speed,
            ),
        ] {
            let expected = if valid {
                Ok(())
            } else {
                Err(ModelError::OutsideProfile(param))
            };
            assert_eq!(p.validate_command(Output::Main, command), expected);
            assert_eq!(p.validate(Output::Main, &look), expected);
        }
    }
}

#[test]
fn unsupported_and_missing_outputs_are_distinct() {
    let p = profile();
    for cmd in [
        Command::Mode(Mode::White(Percent::FULL)),
        Command::Mode(Mode::Ct(WhiteMix { warm: percent(50) })),
    ] {
        assert!(matches!(
            p.validate_command(Output::Main, cmd),
            Err(ModelError::Unsupported(_))
        ));
        assert_eq!(p.validate_command(Output::Spi, cmd), Ok(()));
    }
    let missing = Output::Channel(NonZeroU8::MIN);
    assert_eq!(
        p.validate(missing, &Look::default()),
        Err(ModelError::MissingOutput(missing))
    );
    assert_eq!(
        p.validate_command(Output::Main, Command::Mode(rgb())),
        Ok(())
    );
    assert_eq!(
        p.validate_command(Output::Spi, Command::Mode(rgb())),
        Err(ModelError::Unsupported(Parameter::Rgb))
    );
}

#[test]
fn numeric_effect_id_alone_does_not_identify_a_mode() {
    let p = profile();
    let check = |key| {
        p.validate_command(
            Output::Main,
            Command::Mode(Mode::Effect {
                key,
                speed: None,
                brightness: None,
            }),
        )
    };
    assert_eq!(check(key()), Ok(()));
    for other in [
        EffectKey {
            catalog: Catalog::Lotus,
            ..key()
        },
        EffectKey {
            kind: EffectKind::HardwareScene,
            ..key()
        },
        EffectKey {
            kind: EffectKind::Sound,
            ..key()
        },
    ] {
        assert_ne!(other, key());
        assert_eq!(check(other), Err(ModelError::IncompatibleEffect(other)));
    }
}

#[test]
fn group_preserves_order_and_scene_rejects_conflicting_entries() {
    let (a, b) = (endpoint(1), endpoint(2));
    let group = Group::new(GroupId(id(1)), "Pokój".into(), [b, a, b]);
    assert_eq!(group.members(), &[b, a]);
    let look = Look {
        mode: Some(rgb()),
        ..Default::default()
    };
    let scene = |entries| Scene::new(SceneId(id(1)), "Wieczór".into(), entries);
    assert_eq!(
        scene(vec![(a, look), (a, Look::default())]),
        Err(ModelError::DuplicateTarget(a))
    );
    assert_eq!(scene(vec![(a, look)]).unwrap().entries(), &[(a, look)]);
}

#[test]
fn sent_is_not_reported_and_partial_failure_retains_the_step() {
    let generation = Generation(2);
    let sent = StampedLook {
        generation,
        look: Look {
            power: Some(true),
            ..Default::default()
        },
    };
    let state = OutputState {
        last_sent: Some(sent),
        ..Default::default()
    };
    assert_eq!(state.reported, None);
    assert_ne!(state.last_sent.unwrap().generation, Generation(3));
    let result = OperationResult {
        operation: OperationId(1),
        target: endpoint(2),
        generation,
        last_completed: Some(Command::Power(true)),
        outcome: Outcome::PartiallySent(OperationError::Timeout(Phase::Write)),
    };
    assert_ne!(result.outcome, Outcome::Sent);
    assert_eq!(result.last_completed, Some(Command::Power(true)));
}
