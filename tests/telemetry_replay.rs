//! Run ignored tests with the compressed recordings named by DOTADEM_REPLAY_6996 and
//! DOTADEM_REPLAY_6997 in the environment. Requires the zstd executable on PATH.

use std::collections::HashSet;
use std::io::BufReader;
use std::process::{Command, Stdio};

use dotadem::message::dota::{LinearProjectile, TrackingProjectile};
use dotadem::modifiers::{ActiveModifiersTable, ModifierEntry, ModifierEntryType, ModifierKey};
use dotadem::{DemoMessage, DemoReader, FrameKind, Limits, Message, PacketMessages, StringTables};

#[derive(Debug, Default, PartialEq, Eq)]
struct Census {
    build: Option<u32>,
    orders: usize,
    overhead: usize,
    tracking: usize,
    particles: usize,
    effectiveness: usize,
}

impl Census {
    fn record(
        &mut self,
        message: Message<'_>,
        tables: &mut StringTables,
        modifiers: &mut ActiveModifiersTable<'_>,
    ) {
        match message {
            Message::SpectatorUnitOrders(orders) => {
                for unit in orders.units() {
                    unit.unwrap();
                }
                self.orders += 1;
            }
            Message::OverheadEvent(_) => self.overhead += 1,
            Message::TrackingProjectile(projectile) => match projectile {
                TrackingProjectile::Entity(projectile) => {
                    self.tracking += 1;
                    for point in projectile.particle_cp_data() {
                        point.unwrap().vector().unwrap();
                    }
                }
                TrackingProjectile::Location(projectile) => {
                    projectile.source_loc().unwrap();
                }
            },
            Message::LinearProjectile(LinearProjectile::Create(projectile)) => {
                for point in projectile.particle_cp_data() {
                    point.unwrap().vector().unwrap();
                }
            }
            Message::ParticleManager(particle) => {
                self.particles += 1;
                particle.create_particle().unwrap();
                particle.update_particle_transform().unwrap();
                particle.update_particle_ent().unwrap();
                particle.set_particle_fow_properties().unwrap();
                particle.destroy_particle().unwrap();
            }
            Message::ClearAllStringTables(_) => {
                modifiers.clear();
                tables.clear();
            }
            _ => {
                tables
                    .apply_message(&message, |table, index| {
                        let entry = modifiers.observe(table, index).unwrap();
                        self.effectiveness +=
                            usize::from(entry.is_some_and(|entry| entry.effectiveness.is_some()));
                    })
                    .unwrap();
            }
        }
    }
}

fn replay_test(path_variable: &str, expected: Census) {
    let path = std::env::var_os(path_variable).expect(path_variable);
    let mut compressed = Command::new("zstd")
        .args(["-dc", "--"])
        .arg(path)
        .stdout(Stdio::piped())
        .spawn()
        .expect("start zstd");
    let stream = BufReader::new(compressed.stdout.take().unwrap());
    let limits = Limits {
        max_payload_bytes: 4 << 20,
        max_decompressed_bytes: 4 << 20,
        ..Limits::DEFAULT
    };
    let frames = DemoReader::with_limits(stream, limits).unwrap();
    let mut tables = StringTables::new(limits);
    let mut slots = [None; 4096];
    let mut modifiers = ActiveModifiersTable::new(&mut slots);
    let mut census = Census::default();
    for frame in frames {
        let frame = frame.unwrap();
        let packets = match frame.kind {
            FrameKind::FileHeader => {
                let DemoMessage::FileHeader(header) = frame.decode().unwrap() else {
                    unreachable!();
                };
                census.build = header.dota_build_version();
                continue;
            }
            FrameKind::Packet | FrameKind::SignonPacket => {
                PacketMessages::new(&frame.payload, limits)
            }
            FrameKind::FullPacket => PacketMessages::in_full_packet(&frame.payload, limits),
            _ => continue,
        };
        for packet in packets {
            let packet = packet.unwrap();
            census.record(packet.decode().unwrap(), &mut tables, &mut modifiers);
        }
    }
    assert!(compressed.wait().unwrap().success());
    verify_live_modifiers(&tables, &modifiers);
    println!("{census:?}");
    assert_eq!(census, expected);
}

fn verify_live_modifiers(tables: &StringTables, modifiers: &ActiveModifiersTable<'_>) {
    let table = tables.by_name("ActiveModifiers").unwrap();
    let mut keys = HashSet::new();
    for slot in table.entries() {
        let active = slot
            .value
            .map(|bytes| ModifierEntry::decode(bytes).unwrap())
            .filter(|entry| entry.entry_type == Some(ModifierEntryType::ACTIVE));
        let Some(active) = active else {
            assert_eq!(modifiers.get(slot.index), None);
            continue;
        };
        let instance = modifiers.get(slot.index).unwrap();
        assert_eq!(
            instance.key,
            ModifierKey {
                parent_handle: active.parent.unwrap(),
                index: active.index.unwrap(),
                serial_num: active.serial_num.unwrap(),
            }
        );
        assert_eq!(instance.modifier_class, active.modifier_class);
        assert!(keys.insert(instance.key), "duplicate live modifier");
    }
    assert!(
        modifiers
            .iter()
            .any(|(_, instance)| instance.name(tables).is_some())
    );
}

#[test]
#[ignore = "requires DOTADEM_REPLAY_6996 and zstd"]
fn build_6996_telemetry_census() {
    replay_test(
        "DOTADEM_REPLAY_6996",
        Census {
            build: Some(6996),
            orders: 111_693,
            overhead: 59_961,
            tracking: 14_918,
            particles: 125_814,
            effectiveness: 138_718,
        },
    );
}

#[test]
#[ignore = "requires DOTADEM_REPLAY_6997 and zstd"]
fn build_6997_telemetry_census() {
    replay_test(
        "DOTADEM_REPLAY_6997",
        Census {
            build: Some(6997),
            orders: 55_660,
            overhead: 18_981,
            tracking: 10_498,
            particles: 43_134,
            effectiveness: 53_729,
        },
    );
}
