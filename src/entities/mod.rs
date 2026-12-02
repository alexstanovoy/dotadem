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
//! state at the end of a tick reads the entities then ([`Entities::get`]); [`TickClock`](crate::TickClock) says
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
//! Applying a single packet entities message is atomic: when reading or staging a message fails,
//! live entities, baselines, events, and the deferred queue are left as they were before it. When
//! a valid delta commits and triggers draining queued deferred deltas, each deferred delta commits
//! atomically in order; if a deferred delta fails, earlier committed messages remain applied, the
//! failing deferred delta leaves live state unchanged and stays queued, and callers should treat
//! any parse error as terminal for the match.

mod baselines;
mod diff;
mod fields;
mod scheduler;
mod state;

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TRACKER_ID: AtomicU64 = AtomicU64::new(1);

use baselines::ClassBaseline;
use diff::pointer_of;
use fields::{Scratch, read_update, stage_update};
use scheduler::{Body, Deferred};
use state::{Budget, PreparedEdits, State};

use crate::bits::BitReader;
use crate::decoder::Value;
use crate::error::Fault;
use crate::field_path::FieldPath;
use crate::limits::Limits;
use crate::message::net::PacketEntities;
use crate::message::{Message, MessageError};
use crate::serializers::{Class, Classes, Field, PathError, SerializerId, Serializers};
use crate::string_tables::StringTables;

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

/// How many bits must be left after the entries for the list of deletions to follow them.
const DELETIONS_MIN_BITS: u64 = 12;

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

    /// Invalid entity index sentinel (`MAX_ENTITIES - 1`, i.e. `0x3FFF`).
    const INVALID_INDEX: u32 = MAX_ENTITIES as u32 - 1;

    /// Whether this handle refers to a valid entity slot (neither [`Handle::INVALID`],
    /// `0xFFFF_FFFF`, nor any handle carrying the invalid entity index `0x3FFF`).
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.index() != Self::INVALID_INDEX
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

macro_rules! entity_getters {
    ($($(#[$meta:meta])* $name:ident -> $as:ident ($ret:ty);)+) => {
        $(
            $(#[$meta])*
            #[must_use]
            pub fn $name(&self, path: &FieldPath) -> Option<$ret> {
                self.get(path)?.$as()
            }
        )+
    };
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

    entity_getters! {
        /// The boolean at `path`.
        bool -> as_bool(bool);
        /// The integer at `path`, if it is one and fits.
        ///
        /// Note: signed boxed aliases kept on unsigned varint decoding for wire compatibility
        /// (`PlayerID_t`, `AbilityID_t`, `CEntityIndex`, `CPlayerSlot`, `GameTick_t`) are stored
        /// as zigzag-encoded [`Value::U32`]; use [`Self::zigzag_i32`] for those fields.
        i32 -> as_i32(i32);
        /// The integer at `path`, if it is one and fits.
        u32 -> as_u32(u32);
        /// The zigzag-decoded signed 32-bit integer at `path`, for signed boxed aliases decoded as
        /// unsigned 32-bit varints (such as `PlayerID_t`, `AbilityID_t`, `CEntityIndex`,
        /// `CPlayerSlot`, or `GameTick_t`).
        zigzag_i32 -> as_zigzag_i32(i32);
        /// The integer at `path`, if it is one and fits.
        i64 -> as_i64(i64);
        /// The integer at `path`, if it is one and fits.
        u64 -> as_u64(u64);
        /// The float at `path`.
        f32 -> as_f32(f32);
        /// The two-dimensional vector at `path`.
        vector2 -> as_vector2([f32; 2]);
        /// The vector or angles at `path`.
        vector3 -> as_vector3([f32; 3]);
        /// The four-dimensional vector or quaternion at `path`.
        vector4 -> as_vector4([f32; 4]);
        /// The six-component `CTransform` / `CTransformWS` (`position + QAngle`) at `path`.
        transform -> as_transform([f32; 6]);
        /// The text at `path`, if it is a string of valid UTF-8.
        str -> as_str(&str);
        /// The bytes of the string or binary block at `path`.
        bytes -> as_bytes(&[u8]);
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
///
/// Equality and [`Debug`] compare and display only deterministic observable fields; the internal
/// tracker guard used by [`Entities::changed_paths`] is intentionally excluded so two
/// [`Entities`] instances processing identical packets produce identical [`Event`] values.
#[derive(Clone, Copy)]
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
    tracker_id: u64,
    generation: u64,
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.index == other.index
            && self.serial == other.serial
            && self.class_id == other.class_id
            && self.changed == other.changed
            && self.generation == other.generation
    }
}

impl Eq for Event {}

impl std::fmt::Debug for Event {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Event")
            .field("kind", &self.kind)
            .field("index", &self.index)
            .field("serial", &self.serial)
            .field("class_id", &self.class_id)
            .field("changed", &self.changed)
            .field("generation", &self.generation)
            .finish()
    }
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
    /// A full snapshot method received a delta packet entities message.
    #[error("a snapshot cannot be applied from a delta packet entities message")]
    DeltaSnapshot,
}

impl From<state::OverBudget> for EntityFault {
    fn from(over: state::OverBudget) -> Self {
        match over {
            state::OverBudget::Values { limit } => Self::TooManyValues { limit },
            state::OverBudget::Bytes { limit } => Self::TooManyBytes { limit },
        }
    }
}

/// An entity as a queued change refers to it. A change to a slot that holds another entity by
/// the time it is applied is left out.
#[derive(Clone, Copy, Debug)]
struct Target {
    index: u32,
    serial: u32,
    class_id: u32,
}

/// Payload of a staged create or recreate operation (`recreate` carries the diffed paths).
#[derive(Debug)]
struct SpawnOp {
    target: Target,
    spawn_group_handle: u32,
    alternate_baseline: Option<(u64, usize)>,
    state: State,
    baseline_copy: Option<Arc<State>>,
    recreate: Option<Range<u32>>,
}

/// Shared read-only context passed down the staging phase of one packet entities message.
struct ReadCtx<'a> {
    body: &'a Body<'a>,
    tables: &'a StringTables,
    generation: u64,
    changed_base: usize,
    replace: bool,
}

/// What reading a message decided; applying it comes after the whole message is read, so that
/// every decision was taken on the entities as the message found them and committing is infallible.
#[derive(Debug)]
enum Op {
    ClearBaselines,
    SwitchBaselines {
        from: usize,
    },
    Create(SpawnOp),
    Update {
        target: Target,
        edits: PreparedEdits,
        changed: Range<u32>,
        silent: bool,
    },
    Enter(Target),
    Leave(Target),
    Delete(Target),
}

type EntityBaseline = (u32, Arc<State>);

/// The entities of a match.
#[derive(Debug)]
pub struct Entities {
    serializers: Serializers,
    classes: Classes,
    limits: Limits,
    budget: Budget,
    slots: Vec<Option<Entity>>,
    /// Per entity, the two sets of baselines the server keeps (`(class_id, state)` entities were
    /// created in), shared between the sets when the server copies one to the other.
    entity_baselines: Vec<[Option<EntityBaseline>; 2]>,
    /// Per entity slot, `(tables_generation, entry_index)` announced by `alternate_baselines`,
    /// retained even before the entity in that slot is created and cleared on delete/reset.
    alternate_baselines: Vec<Option<(u64, usize)>>,
    /// The parsed baselines of the classes by entry of the baseline table.
    class_baselines: Vec<Option<ClassBaseline>>,
    /// Class baseline changes staged while reading a packet.
    staged_class_baselines: HashMap<usize, ClassBaseline>,
    /// The `StringTables` generation `class_baselines` was populated from.
    baseline_generation: u64,
    server_tick: u32,
    entities_tick: Option<u32>,
    deferred: VecDeque<Deferred>,
    deferred_bytes: usize,
    events: Vec<Event>,
    tracker_id: u64,
    event_generation: u64,
    changed: Vec<FieldPath>,
    staged_changed: Vec<FieldPath>,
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
            entity_baselines: std::iter::repeat_with(|| [None, None])
                .take(MAX_ENTITIES)
                .collect(),
            alternate_baselines: vec![None; MAX_ENTITIES],
            class_baselines: Vec::new(),
            staged_class_baselines: HashMap::new(),
            baseline_generation: 0,
            server_tick: 0,
            entities_tick: None,
            deferred: VecDeque::new(),
            deferred_bytes: 0,
            events: Vec::new(),
            tracker_id: NEXT_TRACKER_ID.fetch_add(1, Ordering::Relaxed),
            event_generation: 0,
            changed: Vec::new(),
            staged_changed: Vec::new(),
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

    fn class_serializer(&self, class_id: u32) -> Result<SerializerId, PathError> {
        self.classes
            .get(class_id)
            .map(Class::serializer)
            .ok_or(PathError::UnknownClass { class_id })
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
        self.serializers
            .path_of(self.class_serializer(class_id)?, name, |_| None)
    }

    /// As [`path`](Self::path) for one entity, which tells which alternative its polymorphic
    /// pointers point to.
    ///
    /// # Errors
    ///
    /// When the name leads to no field.
    pub fn path_in(&self, entity: &Entity, name: &str) -> Result<FieldPath, PathError> {
        self.serializers
            .path_of(self.class_serializer(entity.class_id)?, name, |pointer| {
                pointer_of(entity, pointer)
            })
    }

    /// The dotted name of the field at `path` in an entity, see [`Serializers::name_of`].
    ///
    /// # Errors
    ///
    /// When the path leads to no field.
    pub fn name_in(&self, entity: &Entity, path: &FieldPath) -> Result<String, PathError> {
        self.serializers
            .name_of(self.class_serializer(entity.class_id)?, path, |pointer| {
                pointer_of(entity, pointer)
            })
    }

    /// The field at `path` in an entity, see [`Serializers::resolve`].
    ///
    /// # Errors
    ///
    /// When the path leads to no field.
    pub fn field_in(&self, entity: &Entity, path: &FieldPath) -> Result<&Field, PathError> {
        self.serializers
            .resolve(self.class_serializer(entity.class_id)?, path, |pointer| {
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
    /// values that differ from the ones before. Valid until the next message is applied; returns
    /// an empty slice for a stale event from an earlier message or another [`Entities`] instance.
    #[must_use]
    pub fn changed_paths(&self, event: &Event) -> &[FieldPath] {
        if event.tracker_id != self.tracker_id || event.generation != self.event_generation {
            return &[];
        }
        self.changed
            .get(event.changed.0 as usize..event.changed.1 as usize)
            .unwrap_or(&[])
    }

    fn clear_events(&mut self) {
        self.events.clear();
        self.changed.clear();
        self.event_generation = self.event_generation.wrapping_add(1);
    }

    fn clear_deferred(&mut self) {
        self.deferred.clear();
        self.deferred_bytes = 0;
    }

    /// Drops all live entities, per-entity baselines, cached class baselines, deferred deltas,
    /// and pending events, keeping the serializers, class table, and limits.
    pub fn clear(&mut self) {
        self.slots.fill_with(|| None);
        self.entity_baselines.fill_with(|| [None, None]);
        self.alternate_baselines.fill(None);
        self.class_baselines.clear();
        self.entities_tick = None;
        self.clear_deferred();
        self.clear_events();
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
                self.clear_events();
                self.server_tick = tick.tick.unwrap_or(0);
            }
            Message::PacketEntities(packet) => self.apply(packet, tables)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Applies a packet entities message. Uses `packet.server_tick` when present, falling back to
    /// the tick of the last `net_Tick` message; when `packet.server_tick` is present and the
    /// message is accepted, [`server_tick`](Self::server_tick) is updated to match.
    /// `tables` holds the baselines of the classes.
    ///
    /// A delta from an update that has not been read yet waits for it, up to the limit, and is
    /// applied after the message that makes the server tick pass it. If a queued deferred delta
    /// fails while draining after the triggering message has committed, earlier committed messages
    /// stay applied and the failing deferred delta remains queued without mutating live state.
    ///
    /// For jumping to a `DEM_FullPacket` snapshot (where entities absent from the snapshot must
    /// be removed), use [`apply_snapshot`](Self::apply_snapshot).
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
        let body = Body::read(packet)?;
        let tick = packet.server_tick.unwrap_or(self.server_tick);
        let mut drained_before = false;
        if body.is_delta {
            if body.delta_from == Some(tick) {
                return Err(EntityError::new(EntityFault::SelfReferentialDelta { tick }));
            }
            drained_before = self.drain_deferred(tables, Some(tick), true)?;
            if let Some(delta_from) = body.delta_from
                && self.entities_tick.unwrap_or(0) < delta_from
            {
                self.defer(body, tick, packet.server_tick.is_some())?;
                if !drained_before {
                    self.clear_events();
                }
                return Ok(());
            }
        }
        self.process(&body, tables, tick, !drained_before, false)?;
        if packet.server_tick.is_some() {
            if body.is_delta {
                self.server_tick = self.server_tick.max(tick);
            } else {
                self.server_tick = tick;
            }
        }
        if !body.is_delta {
            self.clear_deferred();
            return Ok(());
        }
        self.drain_deferred(tables, None, false)?;
        Ok(())
    }

    /// Replaces the entire live entity set from a non-delta snapshot (`DEM_FullPacket`), removing
    /// any previously live entity absent from `packet` and clearing stale per-entity baselines
    /// and deferred deltas. Call [`StringTables::replace_snapshot`] with the full packet's string
    /// table snapshot first so class baselines match the snapshot tick.
    ///
    /// Applying a snapshot is atomic: on error, live entities, baselines, events, and deferred
    /// deltas are left untouched. On success, [`events`](Self::events) contains `Created`/
    /// `Entered`/`Updated` for entities in the snapshot and `Left`/`Deleted` for previously live
    /// entities absent from it.
    ///
    /// # Errors
    ///
    /// Returns [`EntityFault::DeltaSnapshot`] if `packet` is a delta message, or any entity
    /// decoding error as in [`apply`](Self::apply).
    pub fn apply_snapshot(
        &mut self,
        packet: &PacketEntities<'_>,
        tables: &StringTables,
    ) -> Result<(), EntityError> {
        let body = Body::read(packet)?;
        if body.is_delta {
            return Err(EntityError::new(EntityFault::DeltaSnapshot));
        }
        let tick = packet.server_tick.unwrap_or(self.server_tick);
        self.process(&body, tables, tick, true, true)?;
        if packet.server_tick.is_some() {
            self.server_tick = tick;
        }
        self.clear_deferred();
        Ok(())
    }

    /// Reads and applies one message as of `tick`. On error, live entity state and events are
    /// unchanged.
    fn process(
        &mut self,
        body: &Body<'_>,
        tables: &StringTables,
        tick: u32,
        clear_events: bool,
        replace: bool,
    ) -> Result<(), EntityError> {
        let generation = self.invalidate_baselines(tables);
        self.ops.clear();
        let ctx = ReadCtx {
            body,
            tables,
            generation,
            changed_base: if clear_events { 0 } else { self.changed.len() },
            replace,
        };
        let mut staged_changed = std::mem::take(&mut self.staged_changed);
        if let Err(error) = self.read_message(&ctx, &mut staged_changed) {
            // Dropping `self.ops` releases every staged budget reservation automatically.
            self.ops.clear();
            self.staged_class_baselines.clear();
            staged_changed.clear();
            self.staged_changed = staged_changed;
            return Err(error);
        }
        self.commit_class_baselines();
        if clear_events {
            self.events.clear();
            self.event_generation = self.event_generation.wrapping_add(1);
            std::mem::swap(&mut self.changed, &mut staged_changed);
            staged_changed.clear();
        } else {
            self.changed.append(&mut staged_changed);
        }
        self.staged_changed = staged_changed;
        let mut ops = std::mem::take(&mut self.ops);
        self.run(&mut ops, body, generation);
        ops.clear();
        self.ops = ops;
        self.entities_tick = Some(if body.is_delta {
            self.entities_tick.map_or(tick, |prev| prev.max(tick))
        } else {
            tick
        });
        Ok(())
    }

    fn read_message(
        &mut self,
        ctx: &ReadCtx<'_>,
        staged_changed: &mut Vec<FieldPath>,
    ) -> Result<(), EntityError> {
        if ctx.replace {
            self.ops.push(Op::ClearBaselines);
        }
        if ctx.body.update_baseline {
            self.ops.push(Op::SwitchBaselines {
                from: ctx.body.baseline,
            });
        }
        let mut seen = [0u64; MAX_ENTITIES / 64];
        let mut reader = BitReader::new(&ctx.body.entity_data);
        let mut index: i64 = -1;
        // Indices ascend, so there are at most `MAX_ENTITIES` entries.
        for _ in 0..ctx.body.updated_entries {
            let start = reader.position();
            self.read_entry(ctx, staged_changed, &mut reader, &mut index, &mut seen)
                .map_err(|error| error.at_bit(start))?;
        }
        if ctx.replace {
            for slot_idx in 0..MAX_ENTITIES {
                if seen[slot_idx / 64] & (1u64 << (slot_idx % 64)) == 0 {
                    self.queue_delete(slot_idx as u32);
                }
            }
        } else if ctx.body.is_delta && reader.bits_left() >= DELETIONS_MIN_BITS {
            self.read_deletions(&mut reader)?;
        }
        Ok(())
    }

    /// Reads the entry of the next entity and decides what to do with it.
    fn read_entry(
        &mut self,
        ctx: &ReadCtx<'_>,
        staged_changed: &mut Vec<FieldPath>,
        reader: &mut BitReader<'_>,
        index: &mut i64,
        seen: &mut [u64; MAX_ENTITIES / 64],
    ) -> Result<(), EntityError> {
        *index += i64::from(reader.read_ubitvar().map_err(EntityError::bits)?) + 1;
        let slot = u32::try_from(*index)
            .ok()
            .filter(|&slot| (slot as usize) < MAX_ENTITIES)
            .ok_or_else(|| EntityError::new(EntityFault::EntityIndex { index: *index }))?;
        let kind = reader
            .read_bits(2)
            .map_err(|fault| EntityError::bits(fault).at(slot))?;
        if ctx.replace && kind != DELETE {
            seen[slot as usize / 64] |= 1u64 << (slot % 64);
        }
        match kind {
            CREATE => self.read_create(ctx, staged_changed, reader, slot),
            UPDATE => self.read_update(ctx, staged_changed, reader, slot),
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
        ctx: &ReadCtx<'_>,
        staged_changed: &mut Vec<FieldPath>,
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
        // An empty slot or surviving sequential Recreate inherits a previously announced alternate
        // or per-entity baseline within the same StringTables generation; direct slot replacement
        // (new serial/class on an occupied slot without prior DELETE) and full snapshot replacement
        // must not inherit the replaced entity's baselines.
        let keep_slot_baselines = !ctx.replace && (existing.is_none() || same);
        let alternate_entry = match ctx.body.alternate_baseline_for(index) {
            Some(entry) => entry,
            None if keep_slot_baselines => self.alternate_baselines[index as usize]
                .filter(|&(gen_id, _)| gen_id == ctx.generation)
                .map(|(_, entry)| entry),
            None => None,
        };
        let mut state = self
            .baseline(
                class_id,
                index,
                alternate_entry,
                keep_slot_baselines,
                ctx.body,
                ctx.tables,
            )
            .map_err(|error| named(&self.classes, class_id, error))?;
        read_update(
            &self.serializers,
            serializer,
            reader,
            &mut state,
            &mut self.scratch,
            self.limits.max_entity_string_bytes,
        )
        .map_err(|fault| named(&self.classes, class_id, EntityError::new(fault)))?;
        let baseline_copy =
            ctx.body
                .update_baseline
                .then(|| {
                    state.try_clone().map(Arc::new).map_err(|over| {
                        named(&self.classes, class_id, EntityError::new(over.into()))
                    })
                })
                .transpose()?;
        let recreate = if same {
            let old = &self.slots[index as usize]
                .as_ref()
                .expect("recreated entity exists")
                .state;
            let diff = self.diff_states(class_id, old, &state);
            Some(self.stage_changed(ctx.changed_base, staged_changed, &diff)?)
        } else {
            None
        };
        self.ops.push(Op::Create(SpawnOp {
            target,
            spawn_group_handle,
            alternate_baseline: alternate_entry.map(|entry| (ctx.generation, entry)),
            state,
            baseline_copy,
            recreate,
        }));
        Ok(())
    }

    fn read_update(
        &mut self,
        ctx: &ReadCtx<'_>,
        staged_changed: &mut Vec<FieldPath>,
        reader: &mut BitReader<'_>,
        index: u32,
    ) -> Result<(), EntityError> {
        let Some(entity) = self.slots[index as usize].as_ref() else {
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
        if ctx.body.has_pvs_vis_bits {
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
            let edits = stage_update(
                &self.serializers,
                serializer,
                reader,
                &entity.state,
                &mut self.scratch,
                self.limits.max_entity_string_bytes,
            )
            .map_err(|fault| named(&self.classes, class_id, EntityError::new(fault)))?;
            let changed =
                self.stage_changed(ctx.changed_base, staged_changed, &self.scratch.paths)?;
            self.ops.push(Op::Update {
                target,
                edits,
                changed,
                silent,
            });
        }
        if leave {
            self.ops.push(Op::Leave(target));
        }
        Ok(())
    }

    fn stage_changed(
        &self,
        changed_base: usize,
        staged_changed: &mut Vec<FieldPath>,
        extra: &[FieldPath],
    ) -> Result<Range<u32>, EntityError> {
        let limit = self.limits.max_entity_bytes;
        let err = || EntityError::new(EntityFault::TooManyBytes { limit });
        let start = changed_base
            .checked_add(staged_changed.len())
            .ok_or_else(err)?;
        let end = start.checked_add(extra.len()).ok_or_else(err)?;
        let end_u32 = u32::try_from(end).map_err(|_| err())?;
        end.checked_mul(std::mem::size_of::<FieldPath>())
            .filter(|&bytes| bytes <= limit)
            .ok_or_else(err)?;
        staged_changed.extend_from_slice(extra);
        Ok(start as u32..end_u32)
    }

    /// Commits what reading the message decided; infallible so live state is never half-mutated.
    fn run(&mut self, ops: &mut Vec<Op>, body: &Body<'_>, generation: u64) {
        for op in ops.drain(..) {
            match op {
                Op::ClearBaselines => {
                    self.entity_baselines.fill_with(|| [None, None]);
                    self.alternate_baselines.fill(None);
                }
                Op::SwitchBaselines { from } => {
                    for kept in &mut self.entity_baselines {
                        kept[1 - from] = kept[from].clone();
                    }
                }
                Op::Create(spawn) => self.commit_create(spawn, body.baseline),
                Op::Update {
                    target,
                    edits,
                    changed,
                    silent,
                } => {
                    if let Some(entity) = self.matching(target) {
                        let buffers = edits.commit(&mut entity.state);
                        self.scratch.recycle(buffers);
                        if !silent {
                            self.event(EventKind::Updated, target, changed);
                        }
                    }
                }
                Op::Enter(target) => self.set_active(target, true),
                Op::Leave(target) => self.set_active(target, false),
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
        self.assign_alternate_baselines(body, generation);
    }

    fn set_active(&mut self, target: Target, active: bool) {
        if let Some(entity) = self.matching(target)
            && std::mem::replace(&mut entity.active, active) != active
        {
            let kind = if active {
                EventKind::Entered
            } else {
                EventKind::Left
            };
            self.event(kind, target, 0..0);
        }
    }

    fn assign_alternate_baselines(&mut self, body: &Body<'_>, generation: u64) {
        // Record alternate baselines for every announced slot, including untouched or not-yet-created slots.
        for &(index, entry) in &body.alternate_baselines {
            self.alternate_baselines[index as usize] = entry.map(|entry| (generation, entry));
        }
    }

    fn commit_create(&mut self, spawn: SpawnOp, baseline: usize) {
        let target = spawn.target;
        let idx = target.index as usize;
        if let Some(changed) = spawn.recreate {
            let Some(entity) = self.matching(target) else {
                return;
            };
            let was_active = std::mem::replace(&mut entity.active, true);
            entity.spawn_group_handle = spawn.spawn_group_handle;
            entity.state = spawn.state;
            self.alternate_baselines[idx] = spawn.alternate_baseline;
            if let Some(copy) = spawn.baseline_copy {
                self.entity_baselines[idx][1 - baseline] = Some((target.class_id, copy));
            }
            if !was_active {
                self.event(EventKind::Entered, target, 0..0);
            }
            if !changed.is_empty() {
                self.event(EventKind::Updated, target, changed);
            }
        } else {
            self.slots[idx] = Some(Entity {
                index: target.index,
                serial: target.serial,
                class_id: target.class_id,
                spawn_group_handle: spawn.spawn_group_handle,
                active: true,
                state: spawn.state,
            });
            self.alternate_baselines[idx] = spawn.alternate_baseline;
            self.event(EventKind::Created, target, 0..0);
            self.event(EventKind::Entered, target, 0..0);
            if let Some(copy) = spawn.baseline_copy {
                self.entity_baselines[idx][1 - baseline] = Some((target.class_id, copy));
            }
        }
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
            tracker_id: self.tracker_id,
            generation: self.event_generation,
        });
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
