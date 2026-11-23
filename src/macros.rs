//! The two macros that define the protocol: `enumerations!` for the kind constants and
//! `messages!` for the message decoders. Everything a table of
//! [`definitions`](crate::definitions) says comes from the same tokens the code is generated
//! from.

/// Defines a module of constants per protobuf enumeration, the `DEFINITIONS` of them all.
macro_rules! enumerations {
    ($(
        $(#[$meta:meta])*
        mod $module:ident = $enum_name:literal in $file:literal : $ty:ty {
            $($constant:ident = $value_name:literal = $value:literal),+ $(,)?
        }
    )+) => {
        $(
            $(#[$meta])*
            pub mod $module {
                $(
                    #[doc = concat!("`", $value_name, "`.")]
                    pub const $constant: $ty = $value;
                )+

                /// The enumeration as the `.proto` file declares it.
                pub const DEFINITION: $crate::definitions::EnumDefinition =
                    $crate::definitions::EnumDefinition {
                        file: $file,
                        name: $enum_name,
                        values: &[$(($value_name, $value)),+],
                    };
            }
        )+

        /// Every enumeration of this module.
        pub(crate) const DEFINITIONS: &[&$crate::definitions::EnumDefinition] =
            &[$(&$module::DEFINITION),+];
    };
}

/// Returns the protobuf field name: an explicit literal if given (for Rust keywords like `type`),
/// otherwise the Rust field identifier.
macro_rules! proto_field_name {
    ($field:ident) => {
        stringify!($field)
    };
    ($field:ident, $proto_name:literal) => {
        $proto_name
    };
}

/// Defines a decoder per protobuf message of one `.proto` file, and the constant `$list` that
/// holds the definitions of them all. A message lists the fields it reads in up to four groups, in this order: `optional`
/// scalars (`Option` fields, decoded eagerly), `repeated` scalars (an iterator), `message` fields
/// (a nested message decoded when asked) and `messages` fields (an iterator of nested messages).
/// Other fields are skipped.
macro_rules! messages {
    ($list:ident in $file:literal; $(
        $(#[$meta:meta])*
        $name:ident = $proto:literal {
            $(optional { $($field:ident $(as $fname:literal)? : $ty:ty = $number:literal),+ $(,)? })?
            $(repeated { $($rfield:ident $(as $rfname:literal)? : $rty:ty = $rnumber:literal),+ $(,)? })?
            $(message { $($mfield:ident $(as $mfname:literal)? : $mty:ident = $mnumber:literal),+ $(,)? })?
            $(messages { $($sfield:ident $(as $sfname:literal)? : $sty:ident = $snumber:literal),+ $(,)? })?
        }
    )+) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy, PartialEq)]
            pub struct $name<'a> {
                raw: &'a [u8],
                $($(
                    #[doc = concat!("`", proto_field_name!($field $(, $fname)?), "`.")]
                    pub $field: Option<$ty>,
                )+)?
                $($( $mfield: Option<&'a [u8]>, )+)?
            }

            impl<'a> $name<'a> {
                /// The fields read, as the `.proto` file declares them.
                pub const DEFINITION: $crate::definitions::MessageDefinition =
                    $crate::definitions::MessageDefinition {
                        file: $file,
                        name: $proto,
                        fields: &[
                            $($(
                                $crate::definitions::FieldDefinition {
                                    name: proto_field_name!($field $(, $fname)?),
                                    number: $number,
                                    proto_type: <$ty as $crate::message::FieldValue>::PROTO_TYPE,
                                    label: $crate::definitions::Label::Single,
                                },
                            )+)?
                            $($(
                                $crate::definitions::FieldDefinition {
                                    name: proto_field_name!($rfield $(, $rfname)?),
                                    number: $rnumber,
                                    proto_type: <$rty as $crate::message::FieldValue>::PROTO_TYPE,
                                    label: $crate::definitions::Label::Repeated,
                                },
                            )+)?
                            $($(
                                $crate::definitions::FieldDefinition {
                                    name: proto_field_name!($mfield $(, $mfname)?),
                                    number: $mnumber,
                                    proto_type: <$mty as $crate::message::Decode>::NAME,
                                    label: $crate::definitions::Label::Single,
                                },
                            )+)?
                            $($(
                                $crate::definitions::FieldDefinition {
                                    name: proto_field_name!($sfield $(, $sfname)?),
                                    number: $snumber,
                                    proto_type: <$sty as $crate::message::Decode>::NAME,
                                    label: $crate::definitions::Label::Repeated,
                                },
                            )+)?
                        ],
                    };

                /// Reads the message from its bytes: the scalar fields at once, the nested and
                /// repeated ones when asked. A field that appears more than once keeps its last
                /// value; unknown fields are skipped.
                ///
                /// # Errors
                ///
                /// When the bytes are not a protobuf message or a field read here has another
                /// wire type than the definition gives it.
                pub fn decode(message: &'a [u8]) -> Result<Self, $crate::message::MessageError> {
                    #[allow(unused_mut)]
                    let mut decoded = Self {
                        raw: message,
                        $($( $field: None, )+)?
                        $($( $mfield: None, )+)?
                    };
                    let mut fields = $crate::protobuf::Fields::new(message);
                    while let Some(next) = fields.next_with_offset() {
                        let (offset, field) = next.map_err(|(offset, fault)| {
                            $crate::message::MessageError::new($proto, offset, fault)
                        })?;
                        #[allow(unused_variables)]
                        let read = |fault| $crate::message::MessageError::new($proto, offset, fault);
                        match field.number {
                            $($(
                                $number => {
                                    decoded.$field = Some(
                                        <$ty as $crate::message::FieldValue>::from_value(
                                            field.number,
                                            field.value,
                                        )
                                        .map_err(read)?,
                                    );
                                }
                            )+)?
                            $($(
                                $mnumber => {
                                    decoded.$mfield = Some(
                                        <&[u8] as $crate::message::FieldValue>::from_value(
                                            field.number,
                                            field.value,
                                        )
                                        .map_err(read)?,
                                    );
                                }
                            )+)?
                            _ => {}
                        }
                    }
                    Ok(decoded)
                }

                $($(
                    #[doc = concat!("The values of `", stringify!($rfield), "`, in order.")]
                    #[must_use]
                    pub fn $rfield(&self) -> $crate::message::Repeated<'a, $rty> {
                        $crate::message::Repeated::new($proto, self.raw, $rnumber)
                    }
                )+)?
                $($(
                    #[doc = concat!("The nested message `", stringify!($mfield), "`, if present.")]
                    ///
                    /// # Errors
                    ///
                    /// When the nested message is malformed.
                    pub fn $mfield(&self) -> Result<Option<$mty<'a>>, $crate::message::MessageError> {
                        self.$mfield.map($mty::decode).transpose()
                    }
                )+)?
                $($(
                    #[doc = concat!("The nested messages `", stringify!($sfield), "`, in order.")]
                    #[must_use]
                    pub fn $sfield(&self) -> $crate::message::Submessages<'a, $sty<'a>> {
                        $crate::message::Submessages::new($proto, self.raw, $snumber)
                    }
                )+)?
            }

            impl<'a> $crate::message::Decode<'a> for $name<'a> {
                const NAME: &'static str = $proto;

                fn decode(message: &'a [u8]) -> Result<Self, $crate::message::MessageError> {
                    Self::decode(message)
                }
            }

            impl std::fmt::Debug for $name<'_> {
                fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter
                        .debug_struct(stringify!($name))
                        $($( .field(stringify!($field), &self.$field) )+)?
                        .finish_non_exhaustive()
                }
            }
        )+

        /// Every message of this file.
        pub(crate) const $list: &[&$crate::definitions::MessageDefinition] =
            &[$(&$name::<'static>::DEFINITION),+];
    };
}
