//! The layout of the entities: serializers, their fields and the decoder of each field.
//!
//! The server describes its entity classes once, in a `CSVCMsg_FlattenedSerializer` message
//! (the content of the send tables frame): a table of symbols, a list of field descriptions
//! that refer to the symbols, and a list of serializers that name the fields they are made of.
//! [`Serializers`] resolves that into an immutable layout. A [`Field`] is one of
//!
//! - a value with a [`Decoder`],
//! - a fixed array of elements,
//! - a vector, whose length is a value of its own and whose elements are created as it grows,
//! - a nested serializer, always present,
//! - a pointer to a serializer that is present when a flag says so, or
//! - a polymorphic pointer, which says which of several serializers is present.
//!
//! A [`FieldPath`] addresses one field in the tree below a class's serializer. The nodes that
//! hold something to read are values, vectors (their length), pointers and polymorphic pointers;
//! [`Field::decoder`] gives the decoder of those and `None` for arrays and nested serializers.
//!
//! Names of fields in dotted form join the names of the fields along the path; an element of an
//! array or vector is its index in four digits: `m_vecPlayerTeamData.0003.m_iKills`. A pointer
//! has no name segment of its own beyond its field's name: its serializer's fields follow it.
//!
//! The classes of a match are in [`Classes`], which maps a class id to its serializer.

mod build;
mod classes;

use std::collections::HashMap;

use crate::decoder::{Decoder, DecoderError};
use crate::error::Fault;
use crate::field_path::FieldPath;
use crate::field_type::{FieldType, FieldTypeError};
use crate::limits::Limits;
use crate::message::MessageError;
use crate::message::net::FlattenedSerializer;

pub use classes::{Class, Classes};

/// The largest array a field declares.
pub const MAX_ARRAY_LENGTH: u16 = 4096;

/// A serializer of a [`Serializers`]; ids are valid for the one that made them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SerializerId(u32);

impl SerializerId {
    /// The position in the message's serializer list.
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// How a field is laid out.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FieldKind {
    /// One value.
    Value(Decoder),
    /// A fixed number of elements.
    Array {
        /// How many.
        length: u16,
        /// What each is.
        element: Box<Field>,
    },
    /// A list of elements of changing length.
    Vector {
        /// What each is.
        element: Box<Field>,
    },
    /// A serializer's fields in place.
    Struct(SerializerId),
    /// A flag, and a serializer's fields when it is set.
    Pointer(SerializerId),
    /// A flag, an index, and the fields of the serializer the index selects when it is set.
    PolymorphicPointer(Box<[SerializerId]>),
}

/// A field of a serializer, or the element of an array or a vector.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    name: Box<str>,
    field_type: FieldType,
    kind: FieldKind,
}

impl Field {
    /// The field's name; empty for the element of an array or vector.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The declared type, as the game spells it. For the element of an array it is the type
    /// of the element, without the count.
    #[must_use]
    pub fn field_type(&self) -> &FieldType {
        &self.field_type
    }

    /// How the field is laid out.
    #[must_use]
    pub fn kind(&self) -> &FieldKind {
        &self.kind
    }

    /// The decoder of what the node itself stores: the value, a vector's length, a pointer's
    /// flag. Arrays and nested serializers store nothing and have none.
    #[must_use]
    pub fn decoder(&self) -> Option<Decoder> {
        match &self.kind {
            FieldKind::Value(decoder) => Some(*decoder),
            FieldKind::Vector { .. } => Some(Decoder::VarUnsigned32),
            FieldKind::Pointer(_) => Some(Decoder::Pointer),
            FieldKind::PolymorphicPointer(types) => Some(Decoder::PolymorphicPointer {
                types: types.len() as u16,
            }),
            FieldKind::Array { .. } | FieldKind::Struct(_) => None,
        }
    }
}

/// A serializer: a named, versioned list of fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Serializer {
    name: Box<str>,
    version: i32,
    /// Positions in `Serializers::fields`.
    fields: Box<[u32]>,
}

impl Serializer {
    /// The name, like `CDOTA_BaseNPC_Hero`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The version.
    #[must_use]
    pub fn version(&self) -> i32 {
        self.version
    }

    /// How many fields.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

/// Why a flattened serializer message cannot be made into a layout.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum SerializerError {
    /// The protobuf message is malformed.
    #[error(transparent)]
    Message(#[from] MessageError),
    /// There is more of something than the limit.
    #[error("{count} {what}, more than the limit of {limit}")]
    Limit {
        /// What there is too much of.
        what: &'static str,
        /// How many there are (at least).
        count: usize,
        /// The limit.
        limit: usize,
    },
    /// A symbol is longer than the limit.
    #[error("symbol {index} is {len} bytes, above the {limit} limit")]
    SymbolTooLong {
        /// The symbol's index.
        index: usize,
        /// Its length.
        len: usize,
        /// The limit.
        limit: usize,
    },
    /// A name or type refers to a symbol the message does not have.
    #[error("{owner} has {what} {index}, but the message has only {symbols} symbols")]
    SymbolIndex {
        /// Who refers to it, like `field 12`.
        owner: String,
        /// Which of its fields.
        what: &'static str,
        /// The index.
        index: i32,
        /// How many symbols there are.
        symbols: usize,
    },
    /// A serializer lists a field the message does not have.
    #[error(
        "serializer {serializer} lists field {index} at position {position}, but the message has only {fields} fields"
    )]
    FieldIndex {
        /// The serializer's name and version.
        serializer: String,
        /// Where in the serializer's list.
        position: usize,
        /// The field index.
        index: i32,
        /// How many fields there are.
        fields: usize,
    },
    /// A field's type is not a type name.
    #[error("field {field} ({name}): {error}")]
    FieldType {
        /// The field's index.
        field: usize,
        /// The field's name.
        name: String,
        /// What is wrong.
        error: FieldTypeError,
    },
    /// An array's length is not a number.
    #[error(
        "field {field} ({name}) is an array of {length:?}, which is not a number from 0 to {MAX_ARRAY_LENGTH}"
    )]
    ArrayLength {
        /// The field's index.
        field: usize,
        /// The field's name.
        name: String,
        /// What is between the brackets.
        length: String,
    },
    /// A vector's type does not say what its elements are.
    #[error(
        "field {field} ({name}) is a vector of type {field_type:?}, which names no element type"
    )]
    VectorElement {
        /// The field's index.
        field: usize,
        /// The field's name.
        name: String,
        /// The type.
        field_type: String,
    },
    /// No decoder can be made for a field.
    #[error("field {field} ({name}): {error}")]
    Decoder {
        /// The field's index.
        field: usize,
        /// The field's name.
        name: String,
        /// What is wrong.
        error: DecoderError,
    },
    /// A field refers to a serializer that is not defined before the first serializer that uses the
    /// field.
    #[error(
        "field {field} ({name}) uses the serializer {serializer}/{version}, which is not defined before it"
    )]
    UnknownSerializer {
        /// The field's index.
        field: usize,
        /// The field's name.
        name: String,
        /// The serializer's name.
        serializer: String,
        /// Its version.
        version: i32,
    },
    /// Two serializers have the same name and version.
    #[error("serializers {first} and {second} are both {name}/{version}")]
    DuplicateSerializer {
        /// The first one's position.
        first: usize,
        /// The second one's position.
        second: usize,
        /// The name.
        name: String,
        /// The version.
        version: i32,
    },
    /// A class id is negative or above the limit.
    #[error("class {name:?} has the id {id}, but ids are 0 to {limit}")]
    ClassId {
        /// The class name.
        name: String,
        /// The id.
        id: i32,
        /// The greatest id.
        limit: usize,
    },
    /// Two classes have the same id.
    #[error("classes {first:?} and {second:?} both have the id {id}")]
    DuplicateClass {
        /// The id.
        id: u32,
        /// The first class name.
        first: String,
        /// The second class name.
        second: String,
    },
    /// A class has no serializer under its name.
    #[error("class {id} {name:?} has no serializer {name}/0")]
    ClassSerializer {
        /// The class id.
        id: u32,
        /// The class name.
        name: String,
    },
    /// The class table states more classes than ids can address.
    #[error("the server states {max_classes} classes, which is not a positive number")]
    MaxClasses {
        /// The number.
        max_classes: i32,
    },
}

/// Why a field path or a field name does not lead to a field.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PathError {
    /// The path itself is malformed.
    #[error(transparent)]
    Path(#[from] Fault),
    /// A component selects something that does not exist.
    #[error("component {depth} of the field path is {index}, but there are only {available} here")]
    Missing {
        /// The component's depth.
        depth: usize,
        /// Its value.
        index: u16,
        /// How many fields or elements there are.
        available: usize,
    },
    /// The path continues below a field that has nothing below it.
    #[error("component {depth} of the field path goes below a field that has no children")]
    Leaf {
        /// The component's depth.
        depth: usize,
    },
    /// The path continues below a polymorphic pointer that is not set.
    #[error("component {depth} of the field path goes below a polymorphic pointer that is not set")]
    PointerUnset {
        /// The component's depth.
        depth: usize,
    },
    /// A polymorphic pointer is set to an alternative it does not have.
    #[error("a polymorphic pointer is set to type {index}, but it has {types}")]
    PointerType {
        /// The selected alternative.
        index: u32,
        /// How many there are.
        types: usize,
    },
    /// No field has this name there.
    #[error("no field named {segment:?} at name segment {depth}")]
    UnknownName {
        /// The segment.
        segment: String,
        /// Its position in the dotted name.
        depth: usize,
    },
    /// The class does not exist.
    #[error("there is no class with the id {class_id}")]
    UnknownClass {
        /// The id.
        class_id: u32,
    },
    /// A segment below an array or vector is not an index.
    #[error("{segment:?} at name segment {depth} is not an element index")]
    BadIndex {
        /// The segment.
        segment: String,
        /// Its position in the dotted name.
        depth: usize,
    },
}

/// What the layout of the entities of a match is made of.
#[derive(Clone, Debug)]
pub struct Serializers {
    serializers: Vec<Serializer>,
    fields: Vec<Field>,
    by_name: HashMap<Box<str>, Vec<(i32, SerializerId)>>,
}

/// What a node of the field tree has below it.
enum Children<'a> {
    Nothing,
    Fields(&'a Serializer),
    Elements {
        element: &'a Field,
        count: Option<u16>,
    },
}

impl Serializers {
    /// Resolves the message, under the default limits.
    ///
    /// # Errors
    ///
    /// When the message is malformed, refers to symbols, fields or serializers that do not exist,
    /// or has a field no decoder can be made for.
    pub fn from_message(message: &FlattenedSerializer<'_>) -> Result<Self, SerializerError> {
        Self::with_limits(message, &Limits::DEFAULT)
    }

    /// Resolves the message, under `limits`.
    ///
    /// # Errors
    ///
    /// See [`from_message`](Self::from_message).
    pub fn with_limits(
        message: &FlattenedSerializer<'_>,
        limits: &Limits,
    ) -> Result<Self, SerializerError> {
        build::build(message, limits)
    }

    /// Decodes and resolves the bytes of a `CSVCMsg_FlattenedSerializer`, such as
    /// [`SendTables::serializer`](crate::message::demo::SendTables::serializer) returns, under
    /// [`Limits::DEFAULT`].
    ///
    /// # Errors
    ///
    /// See [`from_message`](Self::from_message).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SerializerError> {
        Self::from_bytes_with_limits(bytes, &Limits::DEFAULT)
    }

    /// As [`from_bytes`](Self::from_bytes), under `limits`.
    ///
    /// # Errors
    ///
    /// See [`from_message`](Self::from_message).
    pub fn from_bytes_with_limits(bytes: &[u8], limits: &Limits) -> Result<Self, SerializerError> {
        Self::with_limits(&FlattenedSerializer::decode(bytes)?, limits)
    }

    /// How many serializers there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.serializers.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.serializers.is_empty()
    }

    /// Every serializer with its id, in the order of the message.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (SerializerId, &Serializer)> {
        self.serializers
            .iter()
            .enumerate()
            .map(|(index, serializer)| (SerializerId(index as u32), serializer))
    }

    /// The serializer with this id.
    ///
    /// # Panics
    ///
    /// When the id is of another [`Serializers`] and out of range.
    #[must_use]
    pub fn serializer(&self, id: SerializerId) -> &Serializer {
        &self.serializers[id.index()]
    }

    /// The serializer of this name and version.
    #[must_use]
    pub fn find(&self, name: &str, version: i32) -> Option<SerializerId> {
        self.by_name
            .get(name)?
            .iter()
            .find_map(|&(candidate, id)| (candidate == version).then_some(id))
    }

    /// The fields of a serializer, in order.
    ///
    /// # Panics
    ///
    /// When the id is of another [`Serializers`] and out of range.
    pub fn fields(&self, id: SerializerId) -> impl ExactSizeIterator<Item = &Field> {
        self.serializers[id.index()]
            .fields
            .iter()
            .map(|&field| &self.fields[field as usize])
    }

    /// The field at `index` of a serializer.
    ///
    /// # Panics
    ///
    /// When the id is of another [`Serializers`] and out of range.
    #[must_use]
    pub fn field(&self, id: SerializerId, index: usize) -> Option<&Field> {
        let position = *self.serializers[id.index()].fields.get(index)?;
        Some(&self.fields[position as usize])
    }

    fn children<'a>(
        &'a self,
        field: &'a Field,
        prefix: &[u16],
        pointer: &mut impl FnMut(&FieldPath) -> Option<u32>,
    ) -> Result<Children<'a>, PathError> {
        Ok(match &field.kind {
            FieldKind::Value(_) => Children::Nothing,
            FieldKind::Array { length, element } => Children::Elements {
                element,
                count: Some(*length),
            },
            FieldKind::Vector { element } => Children::Elements {
                element,
                count: None,
            },
            FieldKind::Struct(id) | FieldKind::Pointer(id) => {
                Children::Fields(self.serializer(*id))
            }
            FieldKind::PolymorphicPointer(types) => match pointer(&FieldPath::new(prefix)?) {
                None => {
                    return Err(PathError::PointerUnset {
                        depth: prefix.len(),
                    });
                }
                Some(index) => match types.get(index as usize) {
                    Some(&id) => Children::Fields(self.serializer(id)),
                    None => {
                        return Err(PathError::PointerType {
                            index,
                            types: types.len(),
                        });
                    }
                },
            },
        })
    }

    /// The field a path leads to, below the serializer `root`. `pointer` tells which alternative
    /// a polymorphic pointer is set to, given the path of the pointer itself, or `None` when it
    /// is not set; a path that goes below a pointer that is not set does not resolve.
    ///
    /// # Errors
    ///
    /// When a component selects a field or element that does not exist or the path goes below
    /// a field that has nothing below it.
    pub fn resolve(
        &self,
        root: SerializerId,
        path: &FieldPath,
        mut pointer: impl FnMut(&FieldPath) -> Option<u32>,
    ) -> Result<&Field, PathError> {
        self.walk(root, path, &mut pointer, |_| {})
    }

    fn walk<'a>(
        &'a self,
        root: SerializerId,
        path: &FieldPath,
        pointer: &mut impl FnMut(&FieldPath) -> Option<u32>,
        mut visit: impl FnMut(Segment<'a>),
    ) -> Result<&'a Field, PathError> {
        let components = path.components();
        let mut children = Children::Fields(self.serializer(root));
        let mut found = None;
        for (depth, &index) in components.iter().enumerate() {
            let field = match children {
                Children::Nothing => return Err(PathError::Leaf { depth }),
                Children::Fields(serializer) => {
                    let field = self.field_of(serializer, index).ok_or(PathError::Missing {
                        depth,
                        index,
                        available: serializer.len(),
                    })?;
                    visit(Segment::Field(&field.name));
                    field
                }
                Children::Elements { element, count } => {
                    if let Some(count) = count.filter(|&count| index >= count) {
                        return Err(PathError::Missing {
                            depth,
                            index,
                            available: count.into(),
                        });
                    }
                    visit(Segment::Element(index));
                    element
                }
            };
            found = Some(field);
            if depth + 1 < components.len() {
                children = self.children(field, &components[..=depth], pointer)?;
            }
        }
        found.ok_or(PathError::Leaf { depth: 0 })
    }

    fn field_of(&self, serializer: &Serializer, index: u16) -> Option<&Field> {
        let position = *serializer.fields.get(usize::from(index))?;
        Some(&self.fields[position as usize])
    }

    /// The dotted name of the field a path leads to, like `m_vecPlayerTeamData.0003.m_iKills`.
    ///
    /// # Errors
    ///
    /// See [`resolve`](Self::resolve).
    pub fn name_of(
        &self,
        root: SerializerId,
        path: &FieldPath,
        mut pointer: impl FnMut(&FieldPath) -> Option<u32>,
    ) -> Result<String, PathError> {
        let mut name = String::new();
        self.walk(root, path, &mut pointer, |segment| {
            use std::fmt::Write;
            if !name.is_empty() {
                name.push('.');
            }
            match segment {
                Segment::Field(field) => name.push_str(field),
                Segment::Element(index) => {
                    let _ = write!(name, "{index:04}");
                }
            }
        })?;
        Ok(name)
    }

    /// The path of a field from its dotted name (see [`name_of`](Self::name_of)); `pointer` is as
    /// for [`resolve`](Self::resolve). The first of several fields of the same name wins.
    ///
    /// # Errors
    ///
    /// When a segment names no field there or is not an index below an array or vector, or the
    /// index is out of range.
    pub fn path_of(
        &self,
        root: SerializerId,
        name: &str,
        mut pointer: impl FnMut(&FieldPath) -> Option<u32>,
    ) -> Result<FieldPath, PathError> {
        let mut components = Vec::new();
        let mut children = Children::Fields(self.serializer(root));
        let mut segments = name.split('.').enumerate().peekable();
        while let Some((depth, segment)) = segments.next() {
            let (index, field) = match children {
                Children::Nothing => return Err(PathError::Leaf { depth }),
                Children::Fields(serializer) => {
                    let unknown = || PathError::UnknownName {
                        segment: segment.to_owned(),
                        depth,
                    };
                    let index = serializer
                        .fields
                        .iter()
                        .position(|&field| *self.fields[field as usize].name == *segment)
                        .ok_or_else(unknown)?;
                    let index = u16::try_from(index).map_err(|_| unknown())?;
                    (index, self.field_of(serializer, index).ok_or_else(unknown)?)
                }
                Children::Elements { element, count } => {
                    let index = segment.parse::<u16>().map_err(|_| PathError::BadIndex {
                        segment: segment.to_owned(),
                        depth,
                    })?;
                    if let Some(count) = count.filter(|&count| index >= count) {
                        return Err(PathError::Missing {
                            depth,
                            index,
                            available: count.into(),
                        });
                    }
                    (index, element)
                }
            };
            components.push(index);
            // Validates the components so far (depth and range) before going further.
            FieldPath::new(&components)?;
            if segments.peek().is_some() {
                children = self.children(field, &components, &mut pointer)?;
            }
        }
        Ok(FieldPath::new(&components)?)
    }
}

/// One step of a dotted name.
enum Segment<'a> {
    Field(&'a str),
    Element(u16),
}
