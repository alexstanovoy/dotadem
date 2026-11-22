//! The entities of a match: what the game's objects are made of, kept up to date by the
//! `CSVCMsg_PacketEntities` messages of the packets.
//!
//! [`Entities`] is the state machine a sequential reader feeds with the net messages of the packets
//! (in file order, with the string tables applied to [`StringTables`] in between, as the baselines
//! of the classes are in a string table). A packet entities message creates entities, updates
//! some of them, lets them leave the area the client sees and deletes them. An entity is made
//! of the values of the fields its class declares ([`Serializers`]), read from the bit stream of
//! the message as a list of [field paths](crate::field_path) and one value for each. A new
//! entity starts from the baseline of its class (an `instancebaseline` string table entry, itself
//! a list of values), or from a baseline the server said to keep for the entity.
//!
//! The effects of a message are raised as [`Event`]s, which are read after the message was
//! applied: [`Entities::events`]. Every event is about the state the message left, as in the
//! readers that raise them one by one after the message was read. A reader that looks at the
//! state at the end of a tick reads the entities then ([`Entities::get`]); [`TickClock`] says
//! where ticks end.
//!
//! ```no_run
//! use dotadem::{Classes, Demo, DemoMessage, Entities, Message, Serializers, StringTables};
//!
//! # fn run(bytes: &[u8], serializers: Serializers, classes: Classes) -> Result<(), Box<dyn std::error::Error>> {
//! let demo = Demo::parse(bytes)?;
//! let mut tables = StringTables::default();
//! let mut entities = Entities::new(serializers, classes);
//! let health = entities.classes().iter().find(|class| class.name() == "CDOTA_Unit_Hero_Nevermore")
//!     .map(|class| entities.path(class.id(), "m_iHealth")).transpose()?;
//! for frame in demo.frames() {
//!     let frame = frame?;
//!     let DemoMessage::Packet(packet) = frame.decode()? else { continue };
//!     for message in packet.messages() {
//!         let message = message?;
//!         let message = message.decode()?;
//!         tables.apply_message(&message, |_, _| {})?;
//!         entities.apply_message(&message, &tables)?;
//!     }
//!     for entity in entities.iter() {
//!         if let Some(health) = health.as_ref().and_then(|path| entity.get(path)) {
//!             println!("{health:?}");
//!         }
//!     }
//! }
//! # Ok(()) }
//! ```
//!
//! After an error a message may be half applied: the state is to be dropped, not read on.

mod fields;
mod state;

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use crate::bits::BitReader;
use crate::decoder::Value;
use crate::error::Fault;
use crate::field_path::FieldPath;
use crate::limits::Limits;
use crate::message::net::PacketEntities;
use crate::message::{Message, MessageError};
use crate::serializers::{Class, Classes, Field, PathError, Serializers};
use crate::string_tables::StringTables;
use fields::{Scratch, read_update};
use state::{Budget, State};

/// The bits of an entity index.
pub const INDEX_BITS: u32 = 14;
/// How many entities there can be at once: indices are below it.
pub const MAX_ENTITIES: usize = 1 << INDEX_BITS;
/// The bits of an entity's serial number, which tells entities that had the same index apart.
pub const SERIAL_BITS: u32 = 17;
/// The name of the string table that holds the baselines of the classes.
pub const BASELINE_TABLE: &str = "instancebaseline";

/// How a packet says what it does with an entity.
const UPDATE: u32 = 0;
const LEAVE: u32 = 1;
const CREATE: u32 = 2;
const DELETE: u32 = 3;

/// A reference to an entity from another: its index and serial number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Handle(u32);

impl Handle {
    /// The handle fields hold when they refer to no entity.
    pub const INVALID: Self = Self((1 << (INDEX_BITS + 10)) - 1);

    /// The handle of the entity with this index and serial number.
    #[must_use]
    pub fn new(index: u32, serial: u32) -> Self {
        Self(serial << INDEX_BITS | index & (MAX_ENTITIES as u32 - 1))
    }

    /// The handle as a field stores it.
    #[must_use]
    pub fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The number a field stores.
    #[must_use]
    pub fn raw(self) -> u32 {
        self.0
    }

    /// The entity's index.
    #[must_use]
    pub fn index(self) -> u32 {
        self.0 & (MAX_ENTITIES as u32 - 1)
    }

    /// The entity's serial number.
    #[must_use]
    pub fn serial(self) -> u32 {
        self.0 >> INDEX_BITS
    }

    /// Whether it refers to an entity (it is not [`Handle::INVALID`]).
    #[must_use]
    pub fn is_valid(self) -> bool {
        self != Self::INVALID
    }
}

/// One entity: where it is, which class it is of and its values.
#[derive(Debug)]
pub struct Entity {
    index: u32,
    serial: u32,
    class_id: u32,
    spawn_group_handle: u32,
    active: bool,
    state: State,
}

impl Entity {
    /// The slot the entity is in.
    #[must_use]
    pub fn index(&self) -> u32 {
        self.index
    }

    /// The serial number that tells it from the other entities that had the slot.
    #[must_use]
    pub fn serial(&self) -> u32 {
        self.serial
    }

    /// What other entities refer to it with.
    #[must_use]
    pub fn handle(&self) -> Handle {
        Handle::new(self.index, self.serial)
    }

    /// The id of its class, see [`Entities::classes`].
    #[must_use]
    pub fn class_id(&self) -> u32 {
        self.class_id
    }

    /// The spawn group it belongs to: the part of the map it was loaded with.
    #[must_use]
    pub fn spawn_group_handle(&self) -> u32 {
        self.spawn_group_handle
    }

    /// Whether the entity is in the area the client sees. An entity that is not keeps its values
    /// but gets no updates.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// How many values it has: fields that were set, vector lengths and pointers that were set.
    #[must_use]
    pub fn len(&self) -> usize {
        self.state.len()
    }

    /// Whether it has no value.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.state.len() == 0
    }

    /// The value at `path`, if one was set. Vector lengths and pointers are values too (a vector
    /// that was never set has no length here; see [`Entity::vector_length`]).
    #[must_use]
    pub fn get(&self, path: &FieldPath) -> Option<&Value> {
        self.state.get(path)
    }

    /// The length of the vector at `path`, 0 when none was set.
    #[must_use]
    pub fn vector_length(&self, path: &FieldPath) -> u32 {
        self.get(path).and_then(Value::as_u32).unwrap_or(0)
    }

    /// The boolean at `path`.
    #[must_use]
    pub fn bool(&self, path: &FieldPath) -> Option<bool> {
        self.get(path)?.as_bool()
    }

    /// The integer at `path`, if it is one and fits.
    #[must_use]
    pub fn i32(&self, path: &FieldPath) -> Option<i32> {
        self.get(path)?.as_i32()
    }

    /// The integer at `path`, if it is one and fits.
    #[must_use]
    pub fn u32(&self, path: &FieldPath) -> Option<u32> {
        self.get(path)?.as_u32()
    }

    /// The integer at `path`, if it is one and fits.
    #[must_use]
    pub fn i64(&self, path: &FieldPath) -> Option<i64> {
        self.get(path)?.as_i64()
    }

    /// The integer at `path`, if it is one and fits.
    #[must_use]
    pub fn u64(&self, path: &FieldPath) -> Option<u64> {
        self.get(path)?.as_u64()
    }

    /// The float at `path`.
    #[must_use]
    pub fn f32(&self, path: &FieldPath) -> Option<f32> {
        self.get(path)?.as_f32()
    }

    /// The vector or angles at `path`.
    #[must_use]
    pub fn vector3(&self, path: &FieldPath) -> Option<[f32; 3]> {
        self.get(path)?.as_vector3()
    }

    /// The text at `path`, if it is a string of valid UTF-8.
    #[must_use]
    pub fn str(&self, path: &FieldPath) -> Option<&str> {
        self.get(path)?.as_str()
    }

    /// The bytes of the string or binary block at `path`.
    #[must_use]
    pub fn bytes(&self, path: &FieldPath) -> Option<&[u8]> {
        self.get(path)?.as_bytes()
    }

    /// The reference to an entity at `path`: a field of a handle type.
    #[must_use]
    pub fn handle_at(&self, path: &FieldPath) -> Option<Handle> {
        self.get(path)?.as_u32().map(Handle::from_raw)
    }

    /// Every value with its path, in ascending path order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (FieldPath, &Value)> {
        self.state.iter()
    }
}

/// What happened to an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EventKind {
    /// The entity was created, with its values from the baseline and the message.
    Created,
    /// Values changed: [`Entities::changed_paths`] lists them.
    Updated,
    /// The entity does not exist any more.
    Deleted,
    /// The entity came into the area the client sees (always right after it was created).
    Entered,
    /// The entity left the area the client sees; it still exists.
    Left,
}

/// An effect of a packet entities message on an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// What happened.
    pub kind: EventKind,
    /// The entity's index.
    pub index: u32,
    /// The entity's serial number.
    pub serial: u32,
    /// The entity's class id.
    pub class_id: u32,
    changed: (u32, u32),
}

/// Why a packet entities message could not be applied: which entity and bit of its data, and what
/// is wrong.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct EntityError {
    /// The entity the fault is about, when the message got that far.
    pub index: Option<u32>,
    /// The name of the entity's class, when it is known.
    pub class: Option<String>,
    /// The bit of the message's entity data where the entity's entry starts.
    pub bit: Option<u64>,
    /// Whether the fault is in the baseline the entity starts from.
    pub in_baseline: bool,
    /// What is wrong (boxed to keep the error small: it is returned by every step).
    pub fault: Box<EntityFault>,
}

impl std::fmt::Display for EntityError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("entities")?;
        if let Some(index) = self.index {
            write!(formatter, ", entity {index}")?;
            if let Some(class) = &self.class {
                write!(formatter, " ({class})")?;
            }
        }
        if let Some(bit) = self.bit {
            write!(formatter, " at bit {bit}")?;
        }
        if self.in_baseline {
            formatter.write_str(", in its baseline")?;
        }
        write!(formatter, ": {}", self.fault)
    }
}

impl std::error::Error for EntityError {}

impl From<MessageError> for EntityError {
    fn from(error: MessageError) -> Self {
        EntityError::new(EntityFault::Message(error))
    }
}

impl EntityError {
    fn new(fault: EntityFault) -> Self {
        Self {
            index: None,
            class: None,
            bit: None,
            in_baseline: false,
            fault: Box::new(fault),
        }
    }

    fn bits(fault: Fault) -> Self {
        Self::new(EntityFault::Bits(fault))
    }

    /// Says which entity the fault is about, unless it already says.
    fn at(mut self, index: u32) -> Self {
        self.index.get_or_insert(index);
        self
    }

    /// Says where the entity's entry starts, unless it already says.
    fn at_bit(mut self, bit: u64) -> Self {
        self.bit.get_or_insert(bit);
        self
    }
}

/// What is wrong with a packet entities message.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum EntityFault {
    /// The protobuf message is malformed.
    #[error(transparent)]
    Message(MessageError),
    /// The bit stream of the entity data is malformed or ends early.
    #[error(transparent)]
    Bits(Fault),
    /// A count of the message is negative.
    #[error("{what} is {value}, a count cannot be negative")]
    Negative {
        /// Which one.
        what: &'static str,
        /// Its value.
        value: i32,
    },
    /// An entity index is outside the table.
    #[error("entity index {index} is above the greatest, {max}", max = MAX_ENTITIES - 1)]
    EntityIndex {
        /// The index; negative when a deletion lands before the first slot.
        index: i64,
    },
    /// A message refers to a baseline set that does not exist.
    #[error("baseline {baseline} is not 0 or 1")]
    Baseline {
        /// The number in the message.
        baseline: i32,
    },
    /// The message lists more deletions than there are entities.
    #[error("{count} deletions, more than the {max} entities", max = MAX_ENTITIES)]
    Deletions {
        /// How many.
        count: u32,
    },
    /// A new entity is of a class the server never announced.
    #[error("the class id {class_id} is not in the class table of {classes} classes")]
    UnknownClass {
        /// The id read.
        class_id: u32,
        /// How many classes the table has.
        classes: usize,
    },
    /// An update is for an entity that does not exist.
    #[error("an update is for an entity that does not exist")]
    MissingEntity,
    /// A delta refers to the tick it is read in.
    #[error("a delta update is from the tick {tick} it is read in")]
    SelfReferentialDelta {
        /// The tick.
        tick: u32,
    },
    /// More messages wait for their base than the limit allows.
    #[error("more than {limit} delta updates wait for an update they are from")]
    TooManyDeferred {
        /// The limit.
        limit: usize,
    },
    /// More deferred bytes wait for their base than the limit allows.
    #[error("more than {limit} deferred bytes wait for an update they are from")]
    TooManyDeferredBytes {
        /// The limit.
        limit: usize,
    },
    /// The update's paths do not ascend.
    #[error("path {number} ({path}) does not come after the one before it ({previous})")]
    PathsNotAscending {
        /// Its place in the update, from 0.
        number: usize,
        /// The path.
        path: FieldPath,
        /// The one before.
        previous: FieldPath,
    },
    /// A path leads to no field.
    #[error("path {number} ({path}): {error}")]
    Path {
        /// Its place in the update, from 0.
        number: usize,
        /// The path.
        path: FieldPath,
        /// Why it does not lead to a field.
        error: PathError,
    },
    /// A path leads to a field that has no value of its own.
    #[error("path {number} ({path}) leads to a field that stores nothing")]
    StoresNothing {
        /// Its place in the update, from 0.
        number: usize,
        /// The path.
        path: FieldPath,
    },
    /// A value cannot be read.
    #[error("path {number} ({path}): {fault}")]
    Value {
        /// Its place in the update, from 0.
        number: usize,
        /// The path.
        path: FieldPath,
        /// What is wrong.
        fault: Fault,
    },
    /// A vector is set longer than its path can address.
    #[error(
        "path {number} ({path}) sets a vector to {count} elements, but there is room for {limit}"
    )]
    VectorLength {
        /// Its place in the update, from 0.
        number: usize,
        /// The path.
        path: FieldPath,
        /// The length.
        count: u32,
        /// The most elements.
        limit: u32,
    },
    /// The entities would hold more values than the limit allows.
    #[error("the entities would hold more than {limit} values")]
    TooManyValues {
        /// The limit.
        limit: usize,
    },
    /// The entities would hold more bytes than the limit allows.
    #[error("the entities would hold more than {limit} bytes")]
    TooManyBytes {
        /// The limit.
        limit: usize,
    },
}

impl From<state::OverBudget> for EntityFault {
    fn from(over: state::OverBudget) -> Self {
        match over {
            state::OverBudget::Values { limit } => Self::TooManyValues { limit },
            state::OverBudget::Bytes { limit } => Self::TooManyBytes { limit },
        }
    }
}

/// A message held back until the update it is a delta from has been read.
#[derive(Debug)]
struct Deferred {
    tick: u32,
    body: Body<'static>,
    bytes: usize,
}

/// What `apply` reads of a packet entities message.
#[derive(Debug)]
struct Body<'a> {
    is_delta: bool,
    update_baseline: bool,
    baseline: usize,
    updated_entries: u32,
    has_pvs_vis_bits: bool,
    entity_data: std::borrow::Cow<'a, [u8]>,
    alternate_baselines: Vec<(u32, Option<usize>)>,
    delta_from: Option<u32>,
}

/// An entity as a queued change refers to it. A change to a slot that holds another entity by
/// the time it is applied is left out.
#[derive(Clone, Copy, Debug)]
struct Target {
    index: u32,
    serial: u32,
    class_id: u32,
}

/// What reading a message decided; applying it comes after the whole message is read, so that
/// every decision was taken on the entities as the message found them.
#[derive(Debug)]
enum Op {
    SwitchBaselines {
        from: usize,
    },
    Create {
        target: Target,
        spawn_group_handle: u32,
        state: State,
    },
    Recreate {
        target: Target,
        state: State,
    },
    Update {
        target: Target,
        changed: Range<u32>,
        silent: bool,
    },
    Enter(Target),
    Leave(Target),
    Delete(Target),
}

/// The parsed baseline of a class, keyed by table generation and entry revision.
#[derive(Debug)]
struct ClassBaseline {
    generation: u64,
    revision: u64,
    class_id: u32,
    state: State,
}

/// The entities of a match.
#[derive(Debug)]
pub struct Entities {
    serializers: Serializers,
    classes: Classes,
    limits: Limits,
    budget: Budget,
    slots: Vec<Option<Entity>>,
    /// Per entity, the baseline entry the server told it to use instead of its class's.
    alternate_baselines: Vec<Option<usize>>,
    /// Per entity, the two sets of baselines the server keeps (the states entities were created
    /// in), shared between the sets when the server copies one to the other.
    entity_baselines: Vec<[Option<Arc<State>>; 2]>,
    /// The parsed baselines of the classes by entry of the baseline table.
    class_baselines: Vec<Option<ClassBaseline>>,
    /// The `StringTables` generation `class_baselines` was populated from.
    baseline_generation: u64,
    server_tick: u32,
    entities_tick: Option<u32>,
    deferred: VecDeque<Deferred>,
    deferred_bytes: usize,
    events: Vec<Event>,
    changed: Vec<FieldPath>,
    ops: Vec<Op>,
    scratch: Scratch,
}

impl Entities {
    /// No entities yet, for the classes of a match, under the default limits.
    #[must_use]
    pub fn new(serializers: Serializers, classes: Classes) -> Self {
        Self::with_limits(serializers, classes, Limits::DEFAULT)
    }

    /// As [`new`](Self::new), under `limits`.
    #[must_use]
    pub fn with_limits(serializers: Serializers, classes: Classes, limits: Limits) -> Self {
        Self {
            serializers,
            classes,
            budget: Budget::new(limits.max_entity_values, limits.max_entity_bytes),
            limits,
            slots: std::iter::repeat_with(|| None).take(MAX_ENTITIES).collect(),
            alternate_baselines: vec![None; MAX_ENTITIES],
            entity_baselines: std::iter::repeat_with(|| [None, None])
                .take(MAX_ENTITIES)
                .collect(),
            class_baselines: Vec::new(),
            baseline_generation: 0,
            server_tick: 0,
            entities_tick: None,
            deferred: VecDeque::new(),
            deferred_bytes: 0,
            events: Vec::new(),
            changed: Vec::new(),
            ops: Vec::new(),
            scratch: Scratch::default(),
        }
    }

    /// The layout of the entities.
    #[must_use]
    pub fn serializers(&self) -> &Serializers {
        &self.serializers
    }

    /// The classes of the entities.
    #[must_use]
    pub fn classes(&self) -> &Classes {
        &self.classes
    }

    /// The tick of the last `net_Tick` message.
    #[must_use]
    pub fn server_tick(&self) -> u32 {
        self.server_tick
    }

    /// The entity in slot `index`, active or not.
    #[must_use]
    pub fn get(&self, index: u32) -> Option<&Entity> {
        self.slots.get(index as usize)?.as_ref()
    }

    /// The entity `handle` refers to, if it still exists (the slot may hold another by now).
    #[must_use]
    pub fn by_handle(&self, handle: Handle) -> Option<&Entity> {
        self.get(handle.index())
            .filter(|entity| entity.handle() == handle)
    }

    /// Every entity, active or not, in ascending order of index.
    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.slots.iter().flatten()
    }

    /// The class of an entity.
    #[must_use]
    pub fn class_of(&self, entity: &Entity) -> Option<&Class> {
        self.classes.get(entity.class_id)
    }

    /// The path of the field with a dotted name in the entities of a class, see
    /// [`Serializers::path_of`]. Resolve it once per class and read many entities with it.
    /// A name that goes below a polymorphic pointer cannot be resolved this way: see
    /// [`Entities::path_in`].
    ///
    /// # Errors
    ///
    /// When the class does not exist or the name leads to no field.
    pub fn path(&self, class_id: u32, name: &str) -> Result<FieldPath, PathError> {
        let class = self
            .classes
            .get(class_id)
            .ok_or(PathError::UnknownClass { class_id })?;
        self.serializers.path_of(class.serializer(), name, |_| None)
    }

    /// As [`path`](Self::path) for one entity, which tells which alternative its polymorphic
    /// pointers point to.
    ///
    /// # Errors
    ///
    /// When the name leads to no field.
    pub fn path_in(&self, entity: &Entity, name: &str) -> Result<FieldPath, PathError> {
        let class = self
            .classes
            .get(entity.class_id)
            .ok_or(PathError::UnknownClass {
                class_id: entity.class_id,
            })?;
        self.serializers
            .path_of(class.serializer(), name, |pointer| {
                pointer_of(entity, pointer)
            })
    }

    /// The dotted name of the field at `path` in an entity, see [`Serializers::name_of`].
    ///
    /// # Errors
    ///
    /// When the path leads to no field.
    pub fn name_in(&self, entity: &Entity, path: &FieldPath) -> Result<String, PathError> {
        let class = self
            .classes
            .get(entity.class_id)
            .ok_or(PathError::UnknownClass {
                class_id: entity.class_id,
            })?;
        self.serializers
            .name_of(class.serializer(), path, |pointer| {
                pointer_of(entity, pointer)
            })
    }

    /// The field at `path` in an entity, see [`Serializers::resolve`].
    ///
    /// # Errors
    ///
    /// When the path leads to no field.
    pub fn field_in(&self, entity: &Entity, path: &FieldPath) -> Result<&Field, PathError> {
        let class = self
            .classes
            .get(entity.class_id)
            .ok_or(PathError::UnknownClass {
                class_id: entity.class_id,
            })?;
        self.serializers
            .resolve(class.serializer(), path, |pointer| {
                pointer_of(entity, pointer)
            })
    }

    /// The effects of the last message applied, in the order they happened. Reading the next
    /// message replaces them.
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// The paths an [`EventKind::Updated`] event changed: for an update, the paths the message
    /// lists, in its order; for an entity created again under its old index and serial, the
    /// values that differ from the ones before. Valid until the next message is applied.
    #[must_use]
    pub fn changed_paths(&self, event: &Event) -> &[FieldPath] {
        &self.changed[event.changed.0 as usize..event.changed.1 as usize]
    }

    /// Applies a net message if it is about entities (`net_Tick` and `svc_PacketEntities`), and
    /// gives `false` for any other.
    ///
    /// # Errors
    ///
    /// As [`apply`](Self::apply).
    pub fn apply_message(
        &mut self,
        message: &Message<'_>,
        tables: &StringTables,
    ) -> Result<bool, EntityError> {
        match message {
            Message::Tick(tick) => {
                self.events.clear();
                self.changed.clear();
                self.server_tick = tick.tick.unwrap_or(0);
            }
            Message::PacketEntities(packet) => self.apply(packet, tables)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Applies a packet entities message, read in the tick of the last `net_Tick` message.
    /// `tables` holds the baselines of the classes.
    ///
    /// A delta from an update that has not been read yet waits for it, up to the limit, and is
    /// applied after the message that makes the server tick pass it.
    ///
    /// # Errors
    ///
    /// When the message is malformed: an index or class that does not exist, an update of an
    /// entity that does not exist, a bit stream that ends early or a path that leads nowhere.
    pub fn apply(
        &mut self,
        packet: &PacketEntities<'_>,
        tables: &StringTables,
    ) -> Result<(), EntityError> {
        self.events.clear();
        self.changed.clear();
        let body = Body::read(packet)?;
        if body.is_delta {
            if body.delta_from == Some(self.server_tick) {
                return Err(EntityError::new(EntityFault::SelfReferentialDelta {
                    tick: self.server_tick,
                }));
            }
            if let Some(delta_from) = body.delta_from
                && self.entities_tick.unwrap_or(0) < delta_from
            {
                return self.defer(body);
            }
        } else {
            self.deferred.clear();
            self.deferred_bytes = 0;
        }
        let tick = self.server_tick;
        self.process(&body, tables, tick)?;
        self.drain_deferred(tables)
    }

    fn defer(&mut self, body: Body<'_>) -> Result<(), EntityError> {
        if self.deferred.len() >= self.limits.max_deferred_packets {
            return Err(EntityError::new(EntityFault::TooManyDeferred {
                limit: self.limits.max_deferred_packets,
            }));
        }
        let limit = self.limits.max_deferred_bytes;
        let alt_bytes = body
            .alternate_baselines
            .len()
            .checked_mul(std::mem::size_of::<(u32, Option<usize>)>())
            .ok_or_else(|| EntityError::new(EntityFault::TooManyDeferredBytes { limit }))?;
        let bytes = body
            .entity_data
            .len()
            .checked_add(alt_bytes)
            .ok_or_else(|| EntityError::new(EntityFault::TooManyDeferredBytes { limit }))?;
        let next_bytes = self
            .deferred_bytes
            .checked_add(bytes)
            .filter(|&next| next <= limit)
            .ok_or_else(|| EntityError::new(EntityFault::TooManyDeferredBytes { limit }))?;
        self.deferred.push_back(Deferred {
            tick: self.server_tick,
            body: body.into_owned(),
            bytes,
        });
        self.deferred_bytes = next_bytes;
        Ok(())
    }

    fn drain_deferred(&mut self, tables: &StringTables) -> Result<(), EntityError> {
        loop {
            let current = self.entities_tick.unwrap_or(0);
            let Some(position) = self
                .deferred
                .iter()
                .position(|deferred| deferred.body.delta_from.is_none_or(|from| from <= current))
            else {
                return Ok(());
            };
            if let Some(deferred) = self.deferred.remove(position) {
                self.deferred_bytes -= deferred.bytes;
                self.process(&deferred.body, tables, deferred.tick)?;
            }
        }
    }

    /// Reads and applies one message as of `tick`.
    fn process(
        &mut self,
        body: &Body<'_>,
        tables: &StringTables,
        tick: u32,
    ) -> Result<(), EntityError> {
        let generation = tables.generation();
        if self.baseline_generation != generation {
            self.class_baselines.clear();
            self.baseline_generation = generation;
        }
        self.ops.clear();
        if let Err(error) = self.read_message(body, tables) {
            // The states the message created are not kept.
            self.ops.clear();
            return Err(error);
        }
        let mut ops = std::mem::take(&mut self.ops);
        let result = self.run(&mut ops, body);
        ops.clear();
        self.ops = ops;
        result?;
        self.entities_tick = Some(if body.is_delta {
            self.entities_tick.map_or(tick, |prev| prev.max(tick))
        } else {
            tick
        });
        Ok(())
    }

    fn read_message(&mut self, body: &Body<'_>, tables: &StringTables) -> Result<(), EntityError> {
        if body.update_baseline {
            self.ops.push(Op::SwitchBaselines {
                from: body.baseline,
            });
        }
        for &(index, entry) in &body.alternate_baselines {
            self.alternate_baselines[index as usize] = entry;
        }
        let mut reader = BitReader::new(&body.entity_data);
        let mut index: i64 = -1;
        // Indices ascend, so there are at most `MAX_ENTITIES` entries.
        for _ in 0..body.updated_entries {
            let start = reader.position();
            self.read_entry(body, tables, &mut reader, &mut index)
                .map_err(|error| error.at_bit(start))?;
        }
        if body.is_delta && reader.bits_left() > DELETIONS_MIN_BITS {
            self.read_deletions(&mut reader)?;
        }
        Ok(())
    }

    /// Reads the entry of the next entity and decides what to do with it.
    fn read_entry(
        &mut self,
        body: &Body<'_>,
        tables: &StringTables,
        reader: &mut BitReader<'_>,
        index: &mut i64,
    ) -> Result<(), EntityError> {
        *index += i64::from(reader.read_ubitvar().map_err(EntityError::bits)?) + 1;
        let slot = u32::try_from(*index)
            .ok()
            .filter(|&slot| (slot as usize) < MAX_ENTITIES)
            .ok_or_else(|| EntityError::new(EntityFault::EntityIndex { index: *index }))?;
        let kind = reader
            .read_bits(2)
            .map_err(|fault| EntityError::bits(fault).at(slot))?;
        match kind {
            CREATE => self.read_create(body, tables, reader, slot),
            UPDATE => self.read_update(body, reader, slot),
            LEAVE => {
                if let Some(target) = self.target(slot) {
                    self.ops.push(Op::Leave(target));
                }
                Ok(())
            }
            _ => {
                debug_assert_eq!(kind, DELETE);
                self.queue_delete(slot);
                Ok(())
            }
        }
        .map_err(|error| error.at(slot))
    }

    fn target(&self, index: u32) -> Option<Target> {
        let entity = self.slots[index as usize].as_ref()?;
        Some(Target {
            index,
            serial: entity.serial,
            class_id: entity.class_id,
        })
    }

    fn queue_delete(&mut self, index: u32) {
        if let Some(target) = self.target(index) {
            self.ops.push(Op::Leave(target));
            self.ops.push(Op::Delete(target));
        }
    }

    fn read_deletions(&mut self, reader: &mut BitReader<'_>) -> Result<(), EntityError> {
        let start = reader.position();
        let count = reader
            .read_ubitvar()
            .map_err(|fault| EntityError::bits(fault).at_bit(start))?;
        if count as usize > MAX_ENTITIES {
            return Err(EntityError::new(EntityFault::Deletions { count }).at_bit(start));
        }
        let mut index: i64 = -1;
        for _ in 0..count {
            let at = reader.position();
            let step = reader
                .read_ubitvar()
                .map_err(|fault| EntityError::bits(fault).at_bit(at))?;
            index += i64::from(step);
            if !(0..MAX_ENTITIES as i64).contains(&index) {
                return Err(EntityError::new(EntityFault::EntityIndex { index }).at_bit(at));
            }
            self.queue_delete(index as u32);
        }
        Ok(())
    }

    fn read_create(
        &mut self,
        body: &Body<'_>,
        tables: &StringTables,
        reader: &mut BitReader<'_>,
        index: u32,
    ) -> Result<(), EntityError> {
        let class_id = reader
            .read_bits(self.classes.id_bits())
            .map_err(EntityError::bits)?;
        let serializer = self
            .classes
            .get(class_id)
            .ok_or_else(|| unknown_class(&self.classes, class_id))?
            .serializer();
        let serial = reader
            .read_bits(SERIAL_BITS)
            .map_err(|fault| named(&self.classes, class_id, EntityError::bits(fault)))?;
        let spawn_group_handle = reader
            .read_truncated_varint32()
            .map_err(|fault| named(&self.classes, class_id, EntityError::bits(fault)))?;
        let target = Target {
            index,
            serial,
            class_id,
        };
        let existing = self.target(index);
        let same = existing.is_some_and(|old| old.serial == serial && old.class_id == class_id);
        if let (Some(old), false) = (existing, same) {
            self.ops.push(Op::Leave(old));
            self.ops.push(Op::Delete(old));
        }
        let mut state = self
            .baseline(class_id, index, body, tables)
            .map_err(|error| named(&self.classes, class_id, error))?;
        read_update(
            &self.serializers,
            serializer,
            reader,
            &mut state,
            &mut self.scratch,
        )
        .map_err(|fault| named(&self.classes, class_id, EntityError::new(fault)))?;
        self.ops.push(if same {
            Op::Recreate { target, state }
        } else {
            Op::Create {
                target,
                spawn_group_handle,
                state,
            }
        });
        Ok(())
    }

    fn read_update(
        &mut self,
        body: &Body<'_>,
        reader: &mut BitReader<'_>,
        index: u32,
    ) -> Result<(), EntityError> {
        let Some(entity) = self.slots[index as usize].as_mut() else {
            return Err(EntityError::new(EntityFault::MissingEntity));
        };
        let class_id = entity.class_id;
        let target = Target {
            index,
            serial: entity.serial,
            class_id,
        };
        let serializer = self
            .classes
            .get(class_id)
            .ok_or_else(|| unknown_class(&self.classes, class_id))?
            .serializer();
        let (mut enter, mut leave, mut silent) = (false, false, false);
        let mut has_data = true;
        if body.has_pvs_vis_bits {
            let visibility = reader
                .read_bits(2)
                .map_err(|fault| named(&self.classes, class_id, EntityError::bits(fault)))?;
            let active = visibility & 0b10 != 0;
            has_data = visibility & 0b01 == 0;
            enter = active && !entity.active;
            leave = !active && entity.active;
            silent = !active && !entity.active;
        }
        if enter {
            self.ops.push(Op::Enter(target));
        }
        if has_data {
            read_update(
                &self.serializers,
                serializer,
                reader,
                &mut entity.state,
                &mut self.scratch,
            )
            .map_err(|fault| named(&self.classes, class_id, EntityError::new(fault)))?;
            self.check_changed_budget(self.scratch.paths.len())?;
            let first = self.changed.len() as u32;
            self.changed.extend_from_slice(&self.scratch.paths);
            self.ops.push(Op::Update {
                target,
                changed: first..self.changed.len() as u32,
                silent,
            });
        }
        if leave {
            self.ops.push(Op::Leave(target));
        }
        Ok(())
    }

    fn check_changed_budget(&self, extra: usize) -> Result<(), EntityError> {
        let limit = self.limits.max_entity_bytes;
        let new_len = self
            .changed
            .len()
            .checked_add(extra)
            .ok_or_else(|| EntityError::new(EntityFault::TooManyBytes { limit }))?;
        u32::try_from(new_len)
            .map_err(|_| EntityError::new(EntityFault::TooManyBytes { limit }))?;
        new_len
            .checked_mul(std::mem::size_of::<FieldPath>())
            .filter(|&bytes| bytes <= limit)
            .ok_or_else(|| EntityError::new(EntityFault::TooManyBytes { limit }))?;
        Ok(())
    }

    /// The values a new entity of class `class_id` in slot `index` starts from.
    fn baseline(
        &mut self,
        class_id: u32,
        index: u32,
        body: &Body<'_>,
        tables: &StringTables,
    ) -> Result<State, EntityError> {
        let generation = tables.generation();
        if self.baseline_generation != generation {
            self.class_baselines.clear();
            self.baseline_generation = generation;
        }
        let over = |over: state::OverBudget| EntityError::new(over.into());
        let alternate = self.alternate_baselines[index as usize];
        if body.is_delta
            && alternate.is_none()
            && let Some(kept) = &self.entity_baselines[index as usize][body.baseline]
        {
            return kept.try_clone().map_err(over);
        }
        let table = tables.by_name(BASELINE_TABLE);
        let entry = alternate.or_else(|| {
            let mut digits = [0u8; 10];
            table?.index_of(decimal(class_id, &mut digits))
        });
        let Some(entry) = entry else {
            return Ok(State::new(&self.budget));
        };
        let Some((Some(raw), revision)) = table
            .and_then(|table| table.value_and_revision(entry))
            .filter(|(raw, _)| raw.is_some_and(|bytes| !bytes.is_empty()))
        else {
            if let Some(slot) = self.class_baselines.get_mut(entry) {
                *slot = None;
            }
            return Ok(State::new(&self.budget));
        };
        if self.class_baselines.len() <= entry {
            self.class_baselines.resize_with(entry + 1, || None);
        }
        let cached = &self.class_baselines[entry];
        if !cached.as_ref().is_some_and(|cached| {
            cached.generation == generation
                && cached.revision == revision
                && cached.class_id == class_id
        }) {
            self.class_baselines[entry] = None;
            let class = self
                .classes
                .get(class_id)
                .expect("the class was looked up by the caller");
            let mut state = State::new(&self.budget);
            read_update(
                &self.serializers,
                class.serializer(),
                &mut BitReader::new(raw),
                &mut state,
                &mut self.scratch,
            )
            .map_err(|fault| {
                let mut error = EntityError::new(fault);
                error.in_baseline = true;
                error
            })?;
            self.class_baselines[entry] = Some(ClassBaseline {
                generation,
                revision,
                class_id,
                state,
            });
        }
        let cached = self.class_baselines[entry]
            .as_ref()
            .expect("the baseline was parsed above");
        cached.state.try_clone().map_err(over)
    }

    /// Applies what reading the message decided.
    fn run(&mut self, ops: &mut Vec<Op>, body: &Body<'_>) -> Result<(), EntityError> {
        for op in ops.drain(..) {
            match op {
                Op::SwitchBaselines { from } => {
                    for kept in &mut self.entity_baselines {
                        kept[1 - from] = kept[from].clone();
                    }
                }
                Op::Create {
                    target,
                    spawn_group_handle,
                    state,
                } => {
                    let entity = Entity {
                        index: target.index,
                        serial: target.serial,
                        class_id: target.class_id,
                        spawn_group_handle,
                        active: true,
                        state,
                    };
                    self.slots[target.index as usize] = Some(entity);
                    self.event(EventKind::Created, target, 0..0);
                    self.event(EventKind::Entered, target, 0..0);
                    self.keep_baseline(target.index, body)?;
                }
                Op::Recreate { target, state } => {
                    let Some(entity) = self.matching(target) else {
                        continue;
                    };
                    let was_active = std::mem::replace(&mut entity.active, true);
                    let old = std::mem::replace(&mut entity.state, state);
                    self.keep_baseline(target.index, body)?;
                    if !was_active {
                        self.event(EventKind::Entered, target, 0..0);
                    }
                    let first = self.changed.len() as u32;
                    self.diff(target.index, &old)?;
                    let last = self.changed.len() as u32;
                    if first != last {
                        self.event(EventKind::Updated, target, first..last);
                    }
                }
                Op::Update {
                    target,
                    changed,
                    silent,
                } => {
                    if !silent && self.matching(target).is_some() {
                        self.event(EventKind::Updated, target, changed);
                    }
                }
                Op::Enter(target) => {
                    if let Some(entity) = self.matching(target)
                        && !std::mem::replace(&mut entity.active, true)
                    {
                        self.event(EventKind::Entered, target, 0..0);
                    }
                }
                Op::Leave(target) => {
                    if let Some(entity) = self.matching(target)
                        && std::mem::replace(&mut entity.active, false)
                    {
                        self.event(EventKind::Left, target, 0..0);
                    }
                }
                Op::Delete(target) => {
                    if self.matching(target).is_some() {
                        self.slots[target.index as usize] = None;
                        self.entity_baselines[target.index as usize] = [None, None];
                        self.alternate_baselines[target.index as usize] = None;
                        self.event(EventKind::Deleted, target, 0..0);
                    }
                }
            }
        }
        Ok(())
    }

    /// The entity of a queued change, if the slot still holds it.
    fn matching(&mut self, target: Target) -> Option<&mut Entity> {
        self.slots[target.index as usize]
            .as_mut()
            .filter(|entity| entity.serial == target.serial && entity.class_id == target.class_id)
    }

    fn event(&mut self, kind: EventKind, target: Target, changed: Range<u32>) {
        self.events.push(Event {
            kind,
            index: target.index,
            serial: target.serial,
            class_id: target.class_id,
            changed: (changed.start, changed.end),
        });
    }

    /// When the message says to keep baselines, keeps the state the entity was created in.
    fn keep_baseline(&mut self, index: u32, body: &Body<'_>) -> Result<(), EntityError> {
        if !body.update_baseline {
            return Ok(());
        }
        let entity = self.slots[index as usize]
            .as_ref()
            .expect("the entity was just stored");
        let copy = entity
            .state
            .try_clone()
            .map_err(|over| EntityError::new(over.into()))?;
        self.entity_baselines[index as usize][1 - body.baseline] = Some(Arc::new(copy));
        Ok(())
    }

    /// Appends the values of the entity in slot `index` that differ from `old`, were added, or
    /// were removed from `old`, to the changed paths. Pointers and vector lengths are no values of
    /// their own: what they say is in the values below them.
    fn diff(&mut self, index: u32, old: &State) -> Result<(), EntityError> {
        let Some(entity) = self.slots[index as usize].as_ref() else {
            return Ok(());
        };
        let class = self
            .classes
            .get(entity.class_id)
            .expect("an entity's class exists");
        let is_leaf = |state: &State, path: &FieldPath| {
            self.serializers
                .resolve(class.serializer(), path, |pointer| {
                    pointer_of_state(state, pointer)
                })
                .is_ok_and(|field| matches!(field.kind(), crate::serializers::FieldKind::Value(_)))
        };
        let mut previous = old.iter_keys().peekable();
        let mut emitted = Vec::new();
        for (key, value) in entity.state.iter_keys() {
            while let Some((old_key, _)) = previous.next_if(|&(old_key, _)| old_key < key) {
                let path = state::unpack(old_key);
                if is_leaf(old, &path) {
                    emitted.push(path);
                }
            }
            let path = state::unpack(key);
            let new_leaf = is_leaf(&entity.state, &path);
            if let Some((_, old_value)) = previous.next_if(|&(old_key, _)| old_key == key) {
                let old_leaf = is_leaf(old, &path);
                if (old_leaf || new_leaf) && (old_leaf != new_leaf || !same_value(old_value, value))
                {
                    emitted.push(path);
                }
            } else if new_leaf {
                emitted.push(path);
            }
        }
        for (old_key, _) in previous {
            let path = state::unpack(old_key);
            if is_leaf(old, &path) {
                emitted.push(path);
            }
        }
        self.check_changed_budget(emitted.len())?;
        self.changed.extend(emitted);
        Ok(())
    }
}

/// `error`, with the name of the class `class_id` says.
fn named(classes: &Classes, class_id: u32, mut error: EntityError) -> EntityError {
    error.class = classes.get(class_id).map(|class| class.name().to_owned());
    error
}

fn unknown_class(classes: &Classes, class_id: u32) -> EntityError {
    EntityError::new(EntityFault::UnknownClass {
        class_id,
        classes: classes.len(),
    })
}

/// How many bits must be left after the entries for the list of deletions to follow them.
const DELETIONS_MIN_BITS: u64 = 12;

fn pointer_of(entity: &Entity, pointer: &FieldPath) -> Option<u32> {
    pointer_of_state(&entity.state, pointer)
}

fn pointer_of_state(state: &State, pointer: &FieldPath) -> Option<u32> {
    match state.get(pointer) {
        Some(Value::Pointer(alternative)) => *alternative,
        _ => None,
    }
}

/// Whether two values are the same bit for bit (all NaNs are one value, as when comparing the
/// bits a float is stored in).
fn same_value(a: &Value, b: &Value) -> bool {
    fn bits(number: f32) -> u32 {
        if number.is_nan() {
            0x7fc0_0000
        } else {
            number.to_bits()
        }
    }
    fn all_bits(numbers: &[f32]) -> impl Iterator<Item = u32> + '_ {
        numbers.iter().map(|&number| bits(number))
    }
    match (a, b) {
        (Value::F32(a), Value::F32(b)) => bits(*a) == bits(*b),
        (Value::Vector2(a), Value::Vector2(b)) => all_bits(a).eq(all_bits(b)),
        (Value::Vector3(a), Value::Vector3(b)) => all_bits(a).eq(all_bits(b)),
        (Value::Vector4(a), Value::Vector4(b)) => all_bits(a).eq(all_bits(b)),
        _ => a == b,
    }
}

/// The decimal digits of a number, in `buffer`.
fn decimal(mut number: u32, buffer: &mut [u8; 10]) -> &[u8] {
    let mut start = buffer.len();
    loop {
        start -= 1;
        buffer[start] = b'0' + (number % 10) as u8;
        number /= 10;
        if number == 0 {
            return &buffer[start..];
        }
    }
}

impl<'a> Body<'a> {
    fn read(packet: &PacketEntities<'a>) -> Result<Self, EntityError> {
        let negative = |what, value: i32| EntityError::new(EntityFault::Negative { what, value });
        let updated_entries = packet.updated_entries.unwrap_or(0);
        let updated_entries = u32::try_from(updated_entries)
            .map_err(|_| negative("updated_entries", updated_entries))?;
        let baseline = packet.baseline.unwrap_or(0);
        let baseline = usize::try_from(baseline)
            .ok()
            .filter(|&baseline| baseline < 2)
            .ok_or_else(|| EntityError::new(EntityFault::Baseline { baseline }))?;
        let mut alternate_baselines = Vec::new();
        for alternate in packet.alternate_baselines() {
            let alternate = alternate?;
            if alternate_baselines.len() >= MAX_ENTITIES {
                return Err(EntityError::new(EntityFault::TooManyValues {
                    limit: MAX_ENTITIES,
                }));
            }
            let index = alternate.entity_index.unwrap_or(0);
            let index = u32::try_from(index)
                .ok()
                .filter(|&index| (index as usize) < MAX_ENTITIES)
                .ok_or_else(|| {
                    EntityError::new(EntityFault::EntityIndex {
                        index: i64::from(index),
                    })
                })?;
            let entry = usize::try_from(alternate.baseline_index.unwrap_or(0)).ok();
            alternate_baselines.push((index, entry));
        }
        Ok(Self {
            is_delta: packet.legacy_is_delta.unwrap_or(false),
            update_baseline: packet.update_baseline.unwrap_or(false),
            baseline,
            updated_entries,
            has_pvs_vis_bits: packet.has_pvs_vis_bits_deprecated.unwrap_or(0) != 0,
            entity_data: std::borrow::Cow::Borrowed(packet.entity_data.unwrap_or_default()),
            alternate_baselines,
            delta_from: packet
                .delta_from
                .map_or(Some(0), |value| u32::try_from(value).ok()),
        })
    }

    fn into_owned(self) -> Body<'static> {
        Body {
            entity_data: std::borrow::Cow::Owned(self.entity_data.into_owned()),
            is_delta: self.is_delta,
            update_baseline: self.update_baseline,
            baseline: self.baseline,
            updated_entries: self.updated_entries,
            has_pvs_vis_bits: self.has_pvs_vis_bits,
            alternate_baselines: self.alternate_baselines,
            delta_from: self.delta_from,
        }
    }
}
