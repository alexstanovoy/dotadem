//! The `entities` and `entityprops` stages of the dump: what the entity tracker does with the
//! packets, and what the entities hold at the end of some ticks.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Write;

use dotadem::serializers::FieldKind;
use dotadem::{
    Classes, Demo, DemoMessage, Entities, Entity, EventKind, FieldPath, Message, Serializers,
    StringTables, TickClock, Value,
};

use crate::{fnv1a, quote};

type Fallible<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Which stage runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Events,
    Properties,
}

/// How often `entityprops` looks at the entities, in ticks.
const SAMPLE_EVERY: i64 = 30;
/// The classes of the entities `entityprops` always looks at.
const ALWAYS: [&str; 4] = [
    "CDOTAGamerulesProxy",
    "CDOTA_PlayerResource",
    "CDOTA_DataRadiant",
    "CDOTA_DataDire",
];
const HERO_PREFIX: &str = "CDOTA_Unit_Hero_";
/// The slots of a hero's items and abilities.
const ITEM_SLOTS: usize = 19;
const ABILITY_SLOTS: usize = 35;

/// A value as the two readers render it: the form of the `decoders` stage, `-` for no value,
/// `p1` for a pointer that is set and `x<length>:<hash>` for a binary block.
fn render(entities: &Entities, entity: &Entity, path: &FieldPath, value: Option<&Value>) -> String {
    let kind = entities
        .field_in(entity, path)
        .ok()
        .map(|field| field.kind());
    let Some(value) = value else {
        // A vector that was never set has the length 0.
        return if matches!(kind, Some(FieldKind::Vector { .. })) {
            "i00000000".to_owned()
        } else {
            "-".to_owned()
        };
    };
    if matches!(
        kind,
        Some(FieldKind::Pointer(_) | FieldKind::PolymorphicPointer(_))
    ) {
        return "p1".to_owned();
    }
    render_plain(value)
}

fn render_plain(value: &Value) -> String {
    let components = |values: &[f32]| {
        let hex: Vec<String> = values
            .iter()
            .map(|value| format!("{:08x}", value.to_bits()))
            .collect();
        format!("v{}", hex.join(","))
    };
    match value {
        Value::Bool(flag) => format!("b{}", u8::from(*flag)),
        Value::U32(number) => format!("i{number:08x}"),
        Value::I32(number) => format!("i{:08x}", *number as u32),
        Value::U64(number) => format!("l{number:016x}"),
        Value::I64(number) => format!("l{:016x}", *number as u64),
        Value::F32(number) => format!("f{:08x}", number.to_bits()),
        Value::Vector2(values) => components(values),
        Value::Vector3(values) => components(values),
        Value::Vector4(values) => components(values),
        Value::Transform(values) => components(values.as_slice()),
        Value::String(bytes) => format!("s{}", quote(String::from_utf8_lossy(bytes).as_bytes())),
        Value::Blob(bytes) => format!("x{}:{:016x}", bytes.len(), fnv1a(bytes)),
        Value::Pointer(_) => "p1".to_owned(),
        _ => "?".to_owned(),
    }
}

fn path_text(path: &FieldPath) -> String {
    path.to_string()
}

/// What the stages need from the frames before the entities exist: the layout and the class
/// count.
struct Layout {
    serializers: Option<Serializers>,
    max_classes: Option<i32>,
}

pub fn run(demo: &Demo<'_>, out: &mut impl Write, stage: Stage) -> Fallible {
    let limits = demo.limits();
    let mut clock = TickClock::with_limits(limits);
    let mut tables = StringTables::new(limits);
    let mut layout = Layout {
        serializers: None,
        max_classes: None,
    };
    let mut entities: Option<Entities> = None;
    let mut sampler = Sampler::default();
    for frame in demo.frames() {
        let frame = frame?;
        let step = clock.frame(frame.kind, frame.tick)?;
        if let Some(entities) = &entities {
            for end in step.ended {
                sampler.sample(end.tick, entities, out, stage)?;
            }
        }
        let message = frame.decode()?;
        tables.apply_frame(&message, |_, _| {})?;
        match message {
            DemoMessage::SendTables(tables) => {
                layout.serializers = Some(Serializers::from_bytes_with_limits(
                    tables.serializer()?,
                    &limits,
                )?);
            }
            DemoMessage::ClassInfo(info) if entities.is_none() => {
                let serializers = layout
                    .serializers
                    .take()
                    .ok_or("the class info comes before the send tables")?;
                let max_classes = layout
                    .max_classes
                    .ok_or("the class info comes before the server info")?;
                let classes = Classes::with_limits(&serializers, &info, max_classes, &limits)?;
                entities = Some(Entities::with_limits(serializers, classes, limits));
            }
            DemoMessage::Packet(packet) => {
                for message in packet.messages_with_limits(limits) {
                    let message = message?;
                    let message = message.decode()?;
                    if let Message::ServerInfo(info) = &message {
                        layout.max_classes = info.max_classes;
                    }
                    tables.apply_message(&message, |_, _| {})?;
                    let Some(entities) = &mut entities else {
                        if matches!(message, Message::PacketEntities(_)) {
                            return Err("entities come before the class info".into());
                        }
                        continue;
                    };
                    if entities.apply_message(&message, &tables)? && stage == Stage::Events {
                        events(step.tick, entities, out)?;
                    }
                }
            }
            _ => {}
        }
    }
    if let (Some(entities), Some(end)) = (&entities, clock.finish()) {
        sampler.sample(end.tick, entities, out, stage)?;
    }
    Ok(())
}

/// One line per event of the message just applied.
fn events(tick: i64, entities: &Entities, out: &mut impl Write) -> Fallible {
    for event in entities.events() {
        let class = entities
            .classes()
            .get(event.class_id)
            .map_or("?", |class| class.name());
        let word = match event.kind {
            EventKind::Created => "create",
            EventKind::Updated => "update",
            EventKind::Deleted => "delete",
            EventKind::Entered => "enter",
            EventKind::Left => "leave",
            _ => "?",
        };
        write!(
            out,
            "{tick} {word} {} {} {class}",
            event.index, event.serial
        )?;
        if event.kind == EventKind::Updated {
            let entity = entities
                .get(event.index)
                .ok_or("an updated entity does not exist")?;
            let mut text = String::new();
            let changed = entities.changed_paths(event);
            for path in changed {
                writeln!(
                    text,
                    "{} {}",
                    path_text(path),
                    render(entities, entity, path, entity.get(path))
                )?;
            }
            write!(out, " {} {:016x}", changed.len(), fnv1a(text.as_bytes()))?;
        }
        writeln!(out)?;
    }
    Ok(())
}

/// Whether two values render alike: the same bits (`-0.0` is not `0.0`, a NaN is itself).
fn identical(a: &Value, b: &Value) -> bool {
    fn same(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
    }
    match (a, b) {
        (Value::F32(a), Value::F32(b)) => a.to_bits() == b.to_bits(),
        (Value::Vector2(a), Value::Vector2(b)) => same(a, b),
        (Value::Vector3(a), Value::Vector3(b)) => same(a, b),
        (Value::Vector4(a), Value::Vector4(b)) => same(a, b),
        (Value::Transform(a), Value::Transform(b)) => same(a.as_slice(), b.as_slice()),
        _ => a == b,
    }
}

/// What `entityprops` printed of an entity last time: its serial and its values.
type Printed = (u32, Vec<(FieldPath, Value)>);

/// Prints the entities at the end of every 30th tick, each as the difference from what was printed
/// of it before: the whole state is the first print and the changes since are the next.
#[derive(Default)]
struct Sampler {
    previous: HashMap<u32, Printed>,
    slots: HashMap<u32, Vec<Option<FieldPath>>>,
    /// The dotted name of a value field by class and path, `None` for the paths that hold no
    /// value of their own. It depends on the entity's values only with a polymorphic pointer,
    /// and the data has none.
    names: HashMap<(u32, FieldPath), Option<String>>,
}

impl Sampler {
    fn sample(
        &mut self,
        tick: i64,
        entities: &Entities,
        out: &mut impl Write,
        stage: Stage,
    ) -> Fallible {
        if stage != Stage::Properties || tick < 0 || tick % SAMPLE_EVERY != 0 {
            return Ok(());
        }
        let selected = self.select(entities)?;
        let mut printed = HashMap::new();
        for (index, entity) in selected {
            let class = entities.class_of(entity).map_or("?", |class| class.name());
            let mut current = Vec::new();
            for (path, value) in entity.iter() {
                let name = match self.names.entry((entity.class_id(), path)) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(unknown) => {
                        let leaf = entities
                            .field_in(entity, &path)
                            .is_ok_and(|field| matches!(field.kind(), FieldKind::Value(_)));
                        let name = if leaf {
                            Some(entities.name_in(entity, &path)?)
                        } else {
                            None
                        };
                        unknown.insert(name)
                    }
                };
                if name.is_some() {
                    current.push((path, value.clone()));
                }
            }
            writeln!(
                out,
                "{tick} entity {index} {} {class} props={}",
                entity.serial(),
                current.len()
            )?;
            let empty = Vec::new();
            let before = match self.previous.get(&index) {
                Some((serial, values)) if *serial == entity.serial() => values,
                _ => &empty,
            };
            self.difference(entity.class_id(), before, &current, out)?;
            printed.insert(index, (entity.serial(), current));
        }
        self.previous = printed;
        Ok(())
    }

    /// `+ <path> <name> <value>` for what is new or different in `current`, `- <path>` for what
    /// `before` had and `current` does not, in path order.
    fn difference(
        &self,
        class_id: u32,
        before: &[(FieldPath, Value)],
        current: &[(FieldPath, Value)],
        out: &mut impl Write,
    ) -> Fallible {
        let (mut before, mut current) = (before.iter().peekable(), current.iter().peekable());
        loop {
            let order = match (before.peek(), current.peek()) {
                (None, None) => return Ok(()),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(old), Some(new)) => old.0.cmp(&new.0),
            };
            let line = |path: &FieldPath, value: &Value| -> Fallible<String> {
                let name = self.names[&(class_id, *path)]
                    .as_deref()
                    .ok_or("a printed value has a name")?;
                Ok(format!(
                    "+ {} {name} {}",
                    path_text(path),
                    render_plain(value)
                ))
            };
            match order {
                std::cmp::Ordering::Less => {
                    let (path, _) = before.next().expect("peeked");
                    writeln!(out, "- {}", path_text(path))?;
                }
                std::cmp::Ordering::Greater => {
                    let (path, value) = current.next().expect("peeked");
                    writeln!(out, "{}", line(path, value)?)?;
                }
                std::cmp::Ordering::Equal => {
                    let (_, old) = before.next().expect("peeked");
                    let (path, new) = current.next().expect("peeked");
                    if !identical(old, new) {
                        writeln!(out, "{}", line(path, new)?)?;
                    }
                }
            }
        }
    }

    /// The entities to print, by index: the game rules, the player resource, the team data, the
    /// heroes, and the items and abilities the heroes refer to.
    fn select<'a>(&mut self, entities: &'a Entities) -> Fallible<BTreeMap<u32, &'a Entity>> {
        let mut selected = BTreeMap::new();
        let mut heroes = Vec::new();
        for entity in entities.iter() {
            let class = entities.class_of(entity).map_or("", |class| class.name());
            if ALWAYS.contains(&class) {
                selected.insert(entity.index(), entity);
            } else if class.starts_with(HERO_PREFIX) {
                selected.insert(entity.index(), entity);
                heroes.push(entity);
            }
        }
        for hero in heroes {
            let slots = match self.slots.get(&hero.class_id()) {
                Some(slots) => slots,
                None => {
                    let names = (0..ITEM_SLOTS)
                        .map(|slot| format!("m_hItems.{slot:04}"))
                        .chain((0..ABILITY_SLOTS).map(|slot| format!("m_vecAbilities.{slot:04}")));
                    let paths = names
                        .map(|name| entities.path(hero.class_id(), &name).ok())
                        .collect();
                    self.slots.entry(hero.class_id()).or_insert(paths)
                }
            };
            for path in slots.iter().flatten() {
                let referenced = hero
                    .handle_at(path)
                    .filter(|handle| handle.is_valid())
                    .and_then(|handle| entities.by_handle(handle));
                if let Some(entity) = referenced {
                    selected.insert(entity.index(), entity);
                }
            }
        }
        Ok(selected)
    }
}
