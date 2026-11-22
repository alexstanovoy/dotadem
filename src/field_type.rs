//! The type names of fields: `float32`, `CHandle< CBaseEntity >`, `CNetworkUtlVectorBase<
//! uint8 >`, `CDOTAGameRules*`, `Vector[3]`.
//!
//! A name is a base, optionally followed by generic arguments between `< ` and ` >`, a pointer
//! star and an element count between brackets. The split is the one the game's tools make: the
//! base is the shortest start of the name that leaves a rest of that shape, and the arguments are
//! the longest text between the first `< ` and a ` >` that leaves a rest of that shape.

/// Deepest nesting of generic arguments read.
pub const MAX_DEPTH: usize = 16;
/// Longest type name accepted, in bytes.
pub const MAX_TYPE_NAME_LEN: usize = 1024;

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

/// Splits `name` into `(base, tail)` in linear time, matching the shortest `base` whose remainder
/// has the shape `[< arguments >][*][[count]]`, with the longest `arguments` when `< ` is used.
fn split_name(name: &str) -> (&str, Tail<'_>) {
    // Case A: `< arguments >[*][[count]]`. The longest valid `arguments` ends at the rightmost
    // ` >` whose suffix matches `[*][[count]]`, and the shortest base ends at the first `< `
    // strictly before it.
    let first_open = name.find("< ");
    let generic_match = first_open.and_then(|open| {
        name.rmatch_indices(" >").find_map(|(close, _)| {
            if close < open + 2 {
                return None;
            }
            let (pointer, count) = pointer_and_count(&name[close + 2..])?;
            Some((
                open,
                Tail {
                    generic: Some(&name[open + 2..close]),
                    pointer,
                    count,
                },
            ))
        })
    });

    // Case B: `[*][[count]]` with no generic arguments.
    let (plain_start, plain_tail) = if name.ends_with(']') {
        if let Some(bracket) = name.find('[') {
            let inside = &name[bracket + 1..name.len() - 1];
            if bracket > 0 && name.as_bytes()[bracket - 1] == b'*' {
                (
                    bracket - 1,
                    Tail {
                        generic: None,
                        pointer: true,
                        count: Some(inside),
                    },
                )
            } else {
                (
                    bracket,
                    Tail {
                        generic: None,
                        pointer: false,
                        count: Some(inside),
                    },
                )
            }
        } else {
            (
                name.len(),
                Tail {
                    generic: None,
                    pointer: false,
                    count: None,
                },
            )
        }
    } else if name.ends_with('*') {
        (
            name.len() - 1,
            Tail {
                generic: None,
                pointer: true,
                count: None,
            },
        )
    } else {
        (
            name.len(),
            Tail {
                generic: None,
                pointer: false,
                count: None,
            },
        )
    };

    match generic_match {
        Some((open, tail)) if open <= plain_start => (&name[..open], tail),
        _ => (&name[..plain_start], plain_tail),
    }
}

/// Why a type name does not parse.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FieldTypeError {
    /// The name is longer than the limit.
    #[error("type name is {len} bytes, above the {limit} limit")]
    TooLong {
        /// The name's length in bytes.
        len: usize,
        /// The limit.
        limit: usize,
    },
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
    /// When the name is longer than [`MAX_TYPE_NAME_LEN`], has a line break or nests generic
    /// arguments deeper than [`MAX_DEPTH`].
    pub fn parse(name: &str) -> Result<Self, FieldTypeError> {
        if name.len() > MAX_TYPE_NAME_LEN {
            return Err(FieldTypeError::TooLong {
                len: name.len(),
                limit: MAX_TYPE_NAME_LEN,
            });
        }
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
        let (base, tail) = split_name(name);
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
