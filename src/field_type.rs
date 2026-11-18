//! The type names of fields: `float32`, `CHandle< CBaseEntity >`, `CNetworkUtlVectorBase<
//! uint8 >`, `CDOTAGameRules*`, `Vector[3]`.
//!
//! A name is a base, optionally followed by generic arguments between `< ` and ` >`, a pointer
//! star and an element count between brackets. The split is the one the game's tools make: the
//! base is the shortest start of the name that leaves a rest of that shape, and the arguments are
//! the longest text between the first `< ` and a ` >` that leaves a rest of that shape.

/// Deepest nesting of generic arguments read.
pub const MAX_DEPTH: usize = 16;

/// A parsed type name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldType {
    base: Box<str>,
    generic: Option<Box<FieldType>>,
    pointer: bool,
    count: Option<Box<str>>,
}

/// The shape of what follows a base: generic arguments, pointer, element count.
struct Tail<'a> {
    generic: Option<&'a str>,
    pointer: bool,
    count: Option<&'a str>,
}

/// The part of `rest` after the pointer star that is a count in brackets, or nothing.
fn count_of(rest: &str) -> Option<Option<&str>> {
    if rest.is_empty() {
        return Some(None);
    }
    let inside = rest.strip_prefix('[')?.strip_suffix(']')?;
    Some(Some(inside))
}

/// `[*][[count]]` and nothing else.
fn pointer_and_count(rest: &str) -> Option<(bool, Option<&str>)> {
    if let Some(after) = rest.strip_prefix('*')
        && let Some(count) = count_of(after)
    {
        return Some((true, count));
    }
    count_of(rest).map(|count| (false, count))
}

/// Splits `rest` as `[< arguments >][*][[count]]`, trying the longest arguments first.
fn tail_of(rest: &str) -> Option<Tail<'_>> {
    if let Some(after) = rest.strip_prefix("< ") {
        // The arguments end at a ` >`; longer arguments are tried first.
        for (end, _) in after.rmatch_indices(" >") {
            let arguments = &after[..end];
            if let Some((pointer, count)) = pointer_and_count(&after[end + 2..]) {
                return Some(Tail {
                    generic: Some(arguments),
                    pointer,
                    count,
                });
            }
        }
    }
    pointer_and_count(rest).map(|(pointer, count)| Tail {
        generic: None,
        pointer,
        count,
    })
}

/// Why a type name does not parse.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FieldTypeError {
    /// The name has a line break, which no part of a name can contain.
    #[error("type name {name:?} contains a line break")]
    LineBreak {
        /// The name.
        name: String,
    },
    /// Generic arguments nest deeper than the limit.
    #[error("type name {name:?} nests generic arguments deeper than {limit} levels")]
    TooDeep {
        /// The name.
        name: String,
        /// The limit.
        limit: usize,
    },
}

impl FieldType {
    /// Parses a type name.
    ///
    /// # Errors
    ///
    /// When the name has a line break or nests generic arguments deeper than [`MAX_DEPTH`].
    pub fn parse(name: &str) -> Result<Self, FieldTypeError> {
        Self::parse_at(name, 0)
    }

    fn parse_at(name: &str, depth: usize) -> Result<Self, FieldTypeError> {
        if name.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
            return Err(FieldTypeError::LineBreak {
                name: name.to_owned(),
            });
        }
        if depth > MAX_DEPTH {
            return Err(FieldTypeError::TooDeep {
                name: name.to_owned(),
                limit: MAX_DEPTH,
            });
        }
        // The base is the shortest start of the name whose rest has the shape of a tail; the
        // whole name always does, as an empty rest.
        let (base, tail) = name
            .char_indices()
            .map(|(start, _)| start)
            .chain([name.len()])
            .find_map(|start| tail_of(&name[start..]).map(|tail| (&name[..start], tail)))
            .expect("the empty rest after the whole name is a tail");
        Ok(Self {
            base: base.into(),
            generic: tail
                .generic
                .map(|generic| Self::parse_at(generic, depth + 1).map(Box::new))
                .transpose()?,
            pointer: tail.pointer,
            count: tail.count.map(Into::into),
        })
    }

    /// The name without generic arguments, pointer star and count: `CHandle` for `CHandle<
    /// CBaseEntity >`.
    #[must_use]
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The generic arguments as a type, like `CBaseEntity` in `CHandle< CBaseEntity >`.
    #[must_use]
    pub fn generic(&self) -> Option<&FieldType> {
        self.generic.as_deref()
    }

    /// Whether the name ends in a pointer star (before its count).
    #[must_use]
    pub fn is_pointer(&self) -> bool {
        self.pointer
    }

    /// The text between the brackets: a number, or the name of a constant.
    #[must_use]
    pub fn element_count(&self) -> Option<&str> {
        self.count.as_deref()
    }

    /// The type of an element of an array: the name without its count.
    ///
    /// # Errors
    ///
    /// When the name without the count does not parse, which only a name that parses can have
    /// happen to.
    pub fn element_type(&self) -> Result<Option<FieldType>, FieldTypeError> {
        if self.count.is_none() {
            return Ok(None);
        }
        Self::parse(&self.to_string_with(false)).map(Some)
    }

    fn to_string_with(&self, count: bool) -> String {
        let mut name = String::from(&*self.base);
        if let Some(generic) = &self.generic {
            name.push_str("< ");
            name.push_str(&generic.to_string_with(true));
            name.push_str(" >");
        }
        if self.pointer {
            name.push('*');
        }
        if let (true, Some(element_count)) = (count, &self.count) {
            name.push('[');
            name.push_str(element_count);
            name.push(']');
        }
        name
    }
}

impl std::fmt::Display for FieldType {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.to_string_with(true))
    }
}
