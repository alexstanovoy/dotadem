//! Resolves a `CSVCMsg_FlattenedSerializer` message into a [`Serializers`].
//!
//! Fields are made when the first serializer lists them, in the order of the serializers, and a
//! field can only use serializers that are defined before that one. A field is made once and
//! shared by every serializer that lists it, as the game does it, which is also why the quirks
//! below are applied to a field's first use.
//!
//! Quirks of the game's data, applied to every build:
//! - the range of `m_flRuneTime` is dropped when it spans all floats (a range that wide cannot be
//!   quantized; the field is declared without bits and is read as a whole float);
//! - `m_flSimulationTime` and `m_flAnimTime` are declared floats but sent as unsigned integers
//!   (ticks).
//!
//! The game's earliest builds (before 2015) declared some types wrongly; those are not corrected.

use std::collections::HashMap;

use super::{
    Field, FieldKind, MAX_ARRAY_LENGTH, Serializer, SerializerError, SerializerId, Serializers,
};
use crate::decoder::{Decoder, Encoding};
use crate::field_type::FieldType;
use crate::limits::Limits;
use crate::message::net::{FlattenedSerializer, SerializerFieldEntry};

/// Array lengths the game's tools know by the name of a constant.
const NAMED_LENGTHS: [(&str, u16); 2] =
    [("MAX_ITEM_STOCKS", 8), ("MAX_ABILITY_DRAFT_ABILITIES", 48)];

/// Base types that are pointers to a component's serializer, without a star.
const COMPONENT_TYPES: [&str; 5] = [
    "CBodyComponent",
    "CLightComponent",
    "CPhysicsComponent",
    "CRenderComponent",
    "CPlayerLocalData",
];

/// Base types that are vectors.
const VECTOR_TYPES: [&str; 3] = [
    "CUtlVector",
    "CNetworkUtlVectorBase",
    "CUtlVectorEmbeddedNetworkVar",
];

/// Who a symbol index is read for, for the error message.
#[derive(Clone, Copy)]
enum Owner {
    Field(usize),
    Serializer(usize),
}

impl std::fmt::Display for Owner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Field(index) => write!(formatter, "field {index}"),
            Self::Serializer(index) => write!(formatter, "serializer {index}"),
        }
    }
}

struct Symbols<'m>(Vec<&'m str>);

impl<'m> Symbols<'m> {
    fn read(message: &FlattenedSerializer<'m>, limits: &Limits) -> Result<Self, SerializerError> {
        let mut symbols = Vec::new();
        for symbol in message.symbols() {
            let symbol = symbol?;
            if symbols.len() >= limits.max_symbols {
                return Err(SerializerError::Limit {
                    what: "symbols",
                    count: symbols.len() + 1,
                    limit: limits.max_symbols,
                });
            }
            if symbol.len() > limits.max_symbol_bytes {
                return Err(SerializerError::SymbolTooLong {
                    index: symbols.len(),
                    len: symbol.len(),
                    limit: limits.max_symbol_bytes,
                });
            }
            symbols.push(symbol);
        }
        Ok(Self(symbols))
    }

    /// The symbol at `index`; a message that leaves an index out means index 0.
    fn get(
        &self,
        index: Option<i32>,
        owner: Owner,
        what: &'static str,
    ) -> Result<&'m str, SerializerError> {
        let index = index.unwrap_or(0);
        usize::try_from(index)
            .ok()
            .and_then(|position| self.0.get(position))
            .copied()
            .ok_or_else(|| SerializerError::SymbolIndex {
                owner: owner.to_string(),
                what,
                index,
                symbols: self.0.len(),
            })
    }
}

/// How a field is laid out, decided by its declared type before any quirk is applied.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Pointer,
    Vector,
    Array,
    Value,
}

struct FieldData<'m> {
    name: &'m str,
    field_type: FieldType,
    encoding: Encoding<'m>,
    /// Named custom var serializer (`var_serializer_sym`), such as `minusone` or
    /// `simulationTimeSerializer`.
    var_serializer: Option<&'m str>,
    /// The serializer the field names, and the ones a polymorphic pointer may point to instead.
    serializer: Option<(&'m str, i32)>,
    alternatives: Vec<(&'m str, i32)>,
    category: Category,
    /// Where the field is stored once made.
    made: Option<u32>,
}

impl<'m> FieldData<'m> {
    fn read(
        entry: &SerializerFieldEntry<'m>,
        index: usize,
        symbols: &Symbols<'m>,
        limits: &Limits,
    ) -> Result<Self, SerializerError> {
        let owner = Owner::Field(index);
        let name = symbols.get(entry.var_name_sym, owner, "var_name_sym")?;
        let type_name = symbols.get(entry.var_type_sym, owner, "var_type_sym")?;
        let field_type =
            FieldType::parse(type_name).map_err(|error| SerializerError::FieldType {
                field: index,
                name: name.to_owned(),
                error,
            })?;

        // The decoder of a polymorphic pointer counts its alternatives in 16 bits.
        let max_alternatives = limits.max_polymorphic_types.min(usize::from(u16::MAX));
        let mut serializer = None;
        let mut alternatives = Vec::new();
        if let Some(symbol) = entry.field_serializer_name_sym {
            let version = entry.field_serializer_version.unwrap_or(0);
            let first = symbols.get(Some(symbol), owner, "field_serializer_name_sym")?;
            serializer = Some((first, version));
            alternatives.push((first, version));
            for alternative in entry.polymorphic_types() {
                let alternative = alternative?;
                if alternatives.len() >= max_alternatives {
                    return Err(SerializerError::Limit {
                        what: "polymorphic types of a field",
                        count: alternatives.len() + 1,
                        limit: max_alternatives,
                    });
                }
                alternatives.push((
                    symbols.get(
                        alternative.polymorphic_field_serializer_name_sym,
                        owner,
                        "polymorphic_field_serializer_name_sym",
                    )?,
                    alternative
                        .polymorphic_field_serializer_version
                        .unwrap_or(0),
                ));
            }
        }

        let encoder = entry
            .var_encoder_sym
            .map(|symbol| symbols.get(Some(symbol), owner, "var_encoder_sym"))
            .transpose()?;
        let var_serializer = entry
            .var_serializer_sym
            .map(|symbol| symbols.get(Some(symbol), owner, "var_serializer_sym"))
            .transpose()?;
        Ok(Self {
            name,
            category: category(&field_type, serializer.is_some()),
            field_type,
            encoding: Encoding {
                bit_count: entry.bit_count,
                low_value: entry.low_value,
                high_value: entry.high_value,
                flags: entry.encode_flags,
                encoder,
            },
            var_serializer,
            serializer,
            alternatives,
            made: None,
        })
    }
}

fn category(field_type: &FieldType, names_serializer: bool) -> Category {
    if field_type.is_pointer() || COMPONENT_TYPES.contains(&field_type.base()) {
        Category::Pointer
    } else if names_serializer || VECTOR_TYPES.contains(&field_type.base()) {
        Category::Vector
    } else if field_type.element_count().is_some() && field_type.base() != "char" {
        Category::Array
    } else {
        Category::Value
    }
}

/// The quirks of the data, see the module comment.
fn apply_quirks(data: &mut FieldData<'_>) {
    match data.name {
        "m_flRuneTime" => {
            if data.encoding.high_value == Some(f32::MAX)
                && data.encoding.low_value == Some(-f32::MAX)
            {
                data.encoding.low_value = None;
                data.encoding.high_value = None;
            }
        }
        "m_flSimulationTime" | "m_flAnimTime" => {
            data.field_type = FieldType::parse("uint32").expect("uint32 is a type name");
        }
        _ => {}
    }
    if matches!(
        data.var_serializer,
        Some(
            "simulationTimeSerializer"
                | "funcRotatingSimulationTimeSerializer"
                | "animTimeSerializer"
        )
    ) {
        data.field_type = FieldType::parse("uint32").expect("uint32 is a type name");
    }
}

fn array_length(count: &str) -> Option<u16> {
    NAMED_LENGTHS
        .iter()
        .find_map(|&(name, length)| (name == count).then_some(length))
        .or_else(|| count.parse().ok())
        .filter(|&length| length <= MAX_ARRAY_LENGTH)
}

struct Builder<'m> {
    symbols: Symbols<'m>,
    data: Vec<FieldData<'m>>,
    out: Serializers,
}

impl Builder<'_> {
    fn find(&self, serializer: (&str, i32)) -> Option<SerializerId> {
        self.out.find(serializer.0, serializer.1)
    }

    /// Makes the field at `index` if it was not made yet; returns where it is stored.
    fn make(&mut self, index: usize) -> Result<u32, SerializerError> {
        if let Some(made) = self.data[index].made {
            return Ok(made);
        }
        apply_quirks(&mut self.data[index]);
        let field = self.create(index)?;
        let position = self.out.fields.len() as u32;
        self.out.fields.push(field);
        self.data[index].made = Some(position);
        Ok(position)
    }

    fn create(&self, index: usize) -> Result<Field, SerializerError> {
        let data = &self.data[index];
        let name = data.name;
        let owned_name = || name.to_owned();
        // What one element is: the field itself, or the type inside the array or vector.
        let element_type = match data.category {
            Category::Array => {
                data.field_type
                    .element_type()
                    .map_err(|error| SerializerError::FieldType {
                        field: index,
                        name: owned_name(),
                        error,
                    })?
            }
            Category::Vector => data.field_type.generic().cloned(),
            Category::Pointer | Category::Value => None,
        };
        let element_type = match element_type {
            Some(element_type) => element_type,
            // A vector of serializers need not name its element type; the vector's own type
            // stands in for it. Anything else that has none is not a vector of something.
            None if data.category == Category::Vector && data.serializer.is_none() => {
                return Err(SerializerError::VectorElement {
                    field: index,
                    name: owned_name(),
                    field_type: data.field_type.to_string(),
                });
            }
            None => data.field_type.clone(),
        };

        let unknown_serializer =
            |(serializer, version): (&str, i32)| SerializerError::UnknownSerializer {
                field: index,
                name: owned_name(),
                serializer: serializer.to_owned(),
                version,
            };
        let kind = match data.serializer {
            None if data.var_serializer == Some("minusone") => FieldKind::Value(Decoder::MinusOne),
            None => FieldKind::Value(
                Decoder::resolve(&data.encoding, element_type.base()).map_err(|error| {
                    SerializerError::Decoder {
                        field: index,
                        name: owned_name(),
                        error,
                    }
                })?,
            ),
            Some(_) if data.category == Category::Pointer => {
                let alternatives = data
                    .alternatives
                    .iter()
                    .map(|&alternative| {
                        self.find(alternative)
                            .ok_or_else(|| unknown_serializer(alternative))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                match alternatives[..] {
                    [only] => FieldKind::Pointer(only),
                    _ => FieldKind::PolymorphicPointer(alternatives.into()),
                }
            }
            Some(serializer) => FieldKind::Struct(
                self.find(serializer)
                    .ok_or_else(|| unknown_serializer(serializer))?,
            ),
        };

        let element = |field_type: FieldType, kind: FieldKind| {
            Box::new(Field {
                name: Box::from(""),
                field_type,
                kind,
            })
        };
        let (field_type, kind) = match data.category {
            Category::Array => {
                let count = data.field_type.element_count().unwrap_or_default();
                let length = array_length(count).ok_or_else(|| SerializerError::ArrayLength {
                    field: index,
                    name: owned_name(),
                    length: count.to_owned(),
                })?;
                let element = element(element_type, kind);
                (
                    data.field_type.clone(),
                    FieldKind::Array { length, element },
                )
            }
            Category::Vector => (
                data.field_type.clone(),
                FieldKind::Vector {
                    element: element(element_type, kind),
                },
            ),
            Category::Pointer | Category::Value => (element_type, kind),
        };
        Ok(Field {
            name: name.into(),
            field_type,
            kind,
        })
    }
}

pub(super) fn build(
    message: &FlattenedSerializer<'_>,
    limits: &Limits,
) -> Result<Serializers, SerializerError> {
    let symbols = Symbols::read(message, limits)?;

    let mut data = Vec::new();
    for (index, entry) in message.fields().enumerate() {
        if data.len() >= limits.max_serializer_fields {
            return Err(SerializerError::Limit {
                what: "fields",
                count: data.len() + 1,
                limit: limits.max_serializer_fields,
            });
        }
        data.push(FieldData::read(&entry?, index, &symbols, limits)?);
    }

    let mut builder = Builder {
        symbols,
        data,
        out: Serializers {
            serializers: Vec::new(),
            fields: Vec::new(),
            by_name: HashMap::new(),
        },
    };
    let mut listed = 0usize;
    for (position, entry) in message.serializers().enumerate() {
        let entry = entry?;
        if position >= limits.max_serializers {
            return Err(SerializerError::Limit {
                what: "serializers",
                count: position + 1,
                limit: limits.max_serializers,
            });
        }
        let owner = Owner::Serializer(position);
        let name = builder
            .symbols
            .get(entry.serializer_name_sym, owner, "serializer_name_sym")?;
        let version = entry.serializer_version.unwrap_or(0);
        let mut fields = Vec::new();
        for (listing, index) in entry.fields_index().enumerate() {
            let index = index?;
            listed += 1;
            if listed > limits.max_field_listings {
                return Err(SerializerError::Limit {
                    what: "field listings",
                    count: listed,
                    limit: limits.max_field_listings,
                });
            }
            let field = usize::try_from(index)
                .ok()
                .filter(|&field| field < builder.data.len())
                .ok_or_else(|| SerializerError::FieldIndex {
                    serializer: format!("{name}/{version}"),
                    position: listing,
                    index,
                    fields: builder.data.len(),
                })?;
            fields.push(builder.make(field)?);
        }
        let id = SerializerId(position as u32);
        let versions = builder.out.by_name.entry(name.into()).or_default();
        if let Some(&(_, first)) = versions.iter().find(|&&(known, _)| known == version) {
            return Err(SerializerError::DuplicateSerializer {
                first: first.index(),
                second: position,
                name: name.to_owned(),
                version,
            });
        }
        versions.push((version, id));
        builder.out.serializers.push(Serializer {
            name: name.into(),
            version,
            fields: fields.into(),
        });
    }
    Ok(builder.out)
}
