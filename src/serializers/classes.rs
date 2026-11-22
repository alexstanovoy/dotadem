//! The entity classes of a match: id, name and the serializer that lays their entities out.

use super::{SerializerError, SerializerId, Serializers};
use crate::limits::Limits;
use crate::message::demo::ClassInfo;

/// An entity class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    id: u32,
    name: Box<str>,
    serializer: SerializerId,
}

impl Class {
    /// The id entities refer to the class with.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The class name, like `CDOTA_BaseNPC_Hero`; also the name of its serializer.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The serializer of the class (version 0 of the serializer of its name).
    #[must_use]
    pub fn serializer(&self) -> SerializerId {
        self.serializer
    }
}

/// The classes by id, and how many bits an entity packet spends on a class id.
#[derive(Clone, Debug)]
pub struct Classes {
    slots: Vec<Option<Class>>,
    id_bits: u32,
}

impl Classes {
    /// The classes of a `DEM_ClassInfo` message. `max_classes` is the class count the server
    /// states in its server info; the bits of a class id follow from it.
    ///
    /// # Errors
    ///
    /// When a class id is negative, too large or used twice, a class has no serializer or the
    /// class count is not positive.
    pub fn new(
        serializers: &Serializers,
        info: &ClassInfo<'_>,
        max_classes: i32,
    ) -> Result<Self, SerializerError> {
        Self::with_limits(serializers, info, max_classes, &Limits::DEFAULT)
    }

    /// As [`new`](Self::new), under `limits`.
    ///
    /// # Errors
    ///
    /// See [`new`](Self::new).
    pub fn with_limits(
        serializers: &Serializers,
        info: &ClassInfo<'_>,
        max_classes: i32,
        limits: &Limits,
    ) -> Result<Self, SerializerError> {
        if max_classes < 1 {
            return Err(SerializerError::MaxClasses { max_classes });
        }
        let mut slots: Vec<Option<Class>> = Vec::new();
        for entry in info.classes() {
            let entry = entry?;
            if limits.max_classes == 0 {
                return Err(SerializerError::Limit {
                    what: "classes",
                    count: 1,
                    limit: 0,
                });
            }
            let name = entry.network_name.unwrap_or_default();
            let raw_id = entry.class_id.unwrap_or(0);
            let id = usize::try_from(raw_id)
                .ok()
                .filter(|&id| id < limits.max_classes)
                .ok_or_else(|| SerializerError::ClassId {
                    name: name.to_owned(),
                    id: raw_id,
                    limit: limits.max_classes - 1,
                })?;
            let serializer =
                serializers
                    .find(name, 0)
                    .ok_or_else(|| SerializerError::ClassSerializer {
                        id: id as u32,
                        name: name.to_owned(),
                    })?;
            if slots.len() <= id {
                slots.resize(id + 1, None);
            }
            if let Some(first) = &slots[id] {
                return Err(SerializerError::DuplicateClass {
                    id: id as u32,
                    first: first.name.to_string(),
                    second: name.to_owned(),
                });
            }
            slots[id] = Some(Class {
                id: id as u32,
                name: name.into(),
                serializer,
            });
        }
        Ok(Self {
            slots,
            // The highest set bit of the count, plus one: the server spends this many bits on
            // an id, so that a count that is a power of two still gets a bit for it.
            id_bits: i32::BITS - max_classes.leading_zeros(),
        })
    }

    /// The class with this id.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<&Class> {
        self.slots.get(id as usize)?.as_ref()
    }

    /// How many classes there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    /// Every class, by ascending id.
    pub fn iter(&self) -> impl Iterator<Item = &Class> {
        self.slots.iter().flatten()
    }

    /// How many bits a class id takes in an entity packet.
    #[must_use]
    pub fn id_bits(&self) -> u32 {
        self.id_bits
    }
}
