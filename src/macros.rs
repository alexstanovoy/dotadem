//! The two macros that define the protocol: `enumerations!` for the kind constants and
//! `messages!` for the message decoders. Everything a table of
//! [`definitions`](crate::definitions) says comes from the same tokens the code is generated
//! from.

/// Defines a module of constants per protobuf enumeration, the `DEFINITIONS` of them all.
macro_rules! enumerations {
    ($(
        $(#[$meta:meta])*
        mod $module:ident $(as $wrapper:ident)? = $enum_name:literal in $file:literal : $ty:ty {
            $($constant:ident = $value_name:literal = $value:literal),+ $(,)?
        } $(extra {
            $(
                $(#[$extra_meta:meta])*
                $extra_const:ident = $extra_value:literal
            ),+ $(,)?
        })?
    )+) => {
        $(
            $(#[$meta])*
            pub mod $module {
                $(
                    #[doc = concat!("`", $value_name, "`.")]
                    pub const $constant: $ty = $value;
                )+
                $($(
                    $(#[$extra_meta])*
                    pub const $extra_const: $ty = $extra_value;
                )+)?

                enum_value_type!($enum_name, [$($constant),+ $($(, $extra_const)+)?] $(, $wrapper)?);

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

// Wrappers keep unknown enum values while exposing the checked constants.
macro_rules! enum_value_type {
    ($proto:literal, [$($constant:ident),+]) => {};
    ($proto:literal, [$($constant:ident),+], $name:ident) => {
        #[doc = concat!("A wire value of `", $proto, "`, including unrecognized values.")]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub i32);

        impl $name {
            $(
                #[doc = concat!("The `", stringify!($constant), "` value.")]
                pub const $constant: Self = Self($constant);
            )+
        }

        impl $crate::message::FieldValue<'_> for $name {
            const PROTO_TYPE: &'static str = $proto;
            const WIRE_TYPE: u8 = $crate::protobuf::VARINT;

            fn from_value(
                field: u32,
                value: $crate::protobuf::Value<'_>,
            ) -> Result<Self, $crate::Fault> {
                i32::from_value(field, value).map(Self)
            }
        }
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

// Defaulted scalars expose the default directly; all others retain wire presence.
macro_rules! scalar_type {
    ($ty:ty) => { Option<$ty> };
    ($ty:ty, $default:expr) => { $ty };
}

macro_rules! scalar_value {
    (missing) => {
        None
    };
    (missing, $default:expr) => {
        $default
    };
    ($value:expr) => {
        Some($value)
    };
    ($value:expr, $default:expr) => {
        $value
    };
}

macro_rules! scalar_decoder {
    ($ty:ty) => {
        $ty
    };
    ($ty:ty, $wire:ty) => {
        $wire
    };
}

macro_rules! repeated_type {
    ($lifetime:lifetime, $ty:ty) => { $crate::message::Repeated<$lifetime, $ty> };
    ($lifetime:lifetime, $ty:ty, packed) => { $crate::message::PackedVarints<$lifetime, $ty> };
    ($lifetime:lifetime, $ty:ty, packed_sint32) => { $crate::message::PackedSint32<$lifetime> };
    ($lifetime:lifetime, $ty:ty, packed_floats) => { $crate::message::PackedFloats<$lifetime> };
    ($lifetime:lifetime, $ty:ty, packed_fixed32) => { $crate::message::PackedFixed32<$lifetime> };
    ($lifetime:lifetime, $ty:ty, packed_fixed64) => { $crate::message::PackedFixed64<$lifetime> };
}

macro_rules! repeated_proto_type {
    ($ty:ty) => {
        <$ty as $crate::message::FieldValue>::PROTO_TYPE
    };
    ($ty:ty, packed) => {
        <$ty as $crate::message::FieldValue>::PROTO_TYPE
    };
    ($ty:ty, packed_sint32) => {
        "sint32"
    };
    ($ty:ty, packed_floats) => {
        "float"
    };
    ($ty:ty, packed_fixed32) => {
        "fixed32"
    };
    ($ty:ty, packed_fixed64) => {
        "fixed64"
    };
}

macro_rules! message_decode_nested {
    ($self:ident, $bytes:ident, $mty:ident) => {
        $mty::decode($bytes)
    };
    ($self:ident, $bytes:ident, $mty:ident, propagate) => {
        $mty::decode($bytes).map(|decoded| decoded.with_limits($self.limits))
    };
}

/// Defines a decoder per protobuf message of one `.proto` file, and the constant `$list` that
/// holds the definitions of them all. Optional scalars are read eagerly and may specify an
/// alternate wire type with `as` or a default with `=>`. Repeated fields and nested messages
/// are read on demand. A `lazy` submessage accessor also locates its bytes on demand.
macro_rules! messages {
    ($list:ident in $file:literal; $(
        $(#[$meta:meta])*
        $name:ident $(<$lifetime:lifetime>)? = $proto:literal {
            $(with_limits: $limits_field:ident;)?
            $(optional { $($field:ident $(as $fname:literal)? : $ty:ty $(as $wire:ty)? = $number:literal $(=> $default:expr)?),+ $(,)? })?
            $(repeated { $($rfield:ident $(as $rfname:literal)? : $rty:ty = $rnumber:literal $($packed:ident)?),+ $(,)? })?
            $(message { $($mfield:ident $(as $mfname:literal)? : $mty:ident = $mnumber:literal $($propagate:ident)?),+ $(,)? })?
            $(lazy { $($lfield:ident : $lty:ident = $lnumber:literal),+ $(,)? })?
            $(messages { $($sfield:ident $(as $sfname:literal)? : $sty:ident = $snumber:literal),+ $(,)? })?
        }
    )+) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy, PartialEq)]
            pub struct $name$(<$lifetime>)? {
                $(raw: &$lifetime [u8],)?
                $($limits_field: $crate::Limits,)?
                $($(
                    #[doc = concat!("`", proto_field_name!($field $(, $fname)?), "`.")]
                    pub $field: scalar_type!($ty $(, $default)?),
                )+)?
                $($( $mfield: Option<&'a [u8]>, )+)?
            }

            impl$(<$lifetime>)? $name$(<$lifetime>)? {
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
                                    proto_type: <scalar_decoder!($ty $(, $wire)?) as $crate::message::FieldValue>::PROTO_TYPE,
                                    label: $crate::definitions::Label::Single,
                                },
                            )+)?
                            $($(
                                $crate::definitions::FieldDefinition {
                                    name: proto_field_name!($rfield $(, $rfname)?),
                                    number: $rnumber,
                                    proto_type: repeated_proto_type!($rty $(, $packed)?),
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
                                    name: stringify!($lfield),
                                    number: $lnumber,
                                    proto_type: <$lty as $crate::message::Decode>::NAME,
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
                pub fn decode(message: & $($lifetime)? [u8]) -> Result<Self, $crate::message::MessageError> {
                    #[allow(unused_mut)]
                    let mut decoded = Self {
                        $(raw: { let message: &$lifetime [u8] = message; message },)?
                        $($limits_field: $crate::Limits::DEFAULT,)?
                        $($( $field: scalar_value!(missing $(, $default)?), )+)?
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
                                    let value = <scalar_decoder!($ty $(, $wire)?) as $crate::message::FieldValue>::from_value(
                                        field.number,
                                        field.value,
                                    ).map_err(read)?;
                                    $(let value: $ty = <$ty as From<$wire>>::from(value);)?
                                    decoded.$field = scalar_value!(value $(, $default)?);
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

                $(
                    pub(crate) fn with_limits(mut self, limits: $crate::Limits) -> Self {
                        self.$limits_field = limits;
                        self
                    }
                )?

                $($(
                    #[doc = concat!("The values of `", stringify!($rfield), "`, in order.")]
                    #[must_use]
                    pub fn $rfield(&self) -> repeated_type!('a, $rty $(, $packed)?) {
                        <repeated_type!('a, $rty $(, $packed)?)>::new($proto, self.raw, $rnumber)
                    }
                )+)?
                $($(
                    #[doc = concat!("The nested message `", stringify!($mfield), "`, if present.")]
                    ///
                    /// # Errors
                    ///
                    /// When the nested message is malformed.
                    pub fn $mfield(&self) -> Result<Option<$mty<'a>>, $crate::message::MessageError> {
                        self.$mfield
                            .map(|bytes| message_decode_nested!(self, bytes, $mty $(, $propagate)?))
                            .transpose()
                    }
                )+)?
                $($(
                    #[doc = concat!("The nested message `", stringify!($lfield), "`, if present.")]
                    ///
                    /// # Errors
                    ///
                    /// When the field has the wrong wire type or the nested message is malformed.
                    pub fn $lfield(&self) -> Result<Option<$lty<'a>>, $crate::message::MessageError> {
                        let bytes = $crate::protobuf::bytes_field(self.raw, $lnumber)
                            .map_err(|(offset, fault)| $crate::message::MessageError::new($proto, offset, fault))?;
                        bytes.map($lty::decode).transpose()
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

            impl<'a> $crate::message::Decode<'a> for $name$(<$lifetime>)? {
                const NAME: &'static str = $proto;

                fn decode(message: &'a [u8]) -> Result<Self, $crate::message::MessageError> {
                    Self::decode(message)
                }
            }

            impl$(<$lifetime>)? std::fmt::Debug for $name$(<$lifetime>)? {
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
            &[$(&$name::DEFINITION),+];
    };
}
