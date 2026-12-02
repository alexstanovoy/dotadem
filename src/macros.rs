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

macro_rules! proto_field_name {
    ($field:ident) => {
        stringify!($field)
    };
    ($field:ident, $proto_name:literal) => {
        $proto_name
    };
}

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
    ($lt:lifetime, $ty:ty) => { $crate::message::Repeated<$lt, $ty> };
    ($lt:lifetime, $ty:ty, packed) => { $crate::message::PackedVarints<$lt, $ty> };
    ($lt:lifetime, $ty:ty, packed_sint32) => { $crate::message::PackedSint32<$lt> };
    ($lt:lifetime, $ty:ty, packed_floats) => { $crate::message::PackedFloats<$lt> };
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
/// holds the definitions of them all.
///
/// Field syntax inside `{ ... }`:
/// - `name [as "proto"]: Ty [as Wire] = N [=> default]` — optional scalar, read eagerly.
/// - `rep name [as "proto"]: Ty = N [packed | packed_sint32 | packed_floats]` — repeated scalar.
/// - `msg name [as "proto"]: Ty = N [propagate]` — nested message, bytes saved eagerly.
/// - `lazy name: Ty = N` — nested message, located and decoded on demand.
/// - `msgs name [as "proto"]: Ty = N` — repeated nested messages, decoded on demand.
///
/// When no doc comment is given on a message, `` `ProtoName`. `` is generated automatically.
macro_rules! messages {
    ($list:ident in $file:literal; $(
        $(#[$meta:meta])*
        $name:ident $(<$lifetime:lifetime>)? = $proto:literal {
            $($body:tt)*
        }
    )+) => {
        $(
            messages!(@doc
                [$(#[$meta])*]
                $proto,
                [$file, $name, $($lifetime)?, $proto,]
                [$($body)*]
            );
        )+

        /// Every message of this file.
        pub(crate) const $list: &[&$crate::definitions::MessageDefinition] =
            &[$(&$name::DEFINITION),+];
    };

    (@doc [] $proto:literal, $hdr:tt $body:tt) => {
        messages!(@parse [#[doc = concat!("`", $proto, "`.")]] $hdr [] [] [] [] [] $body);
    };
    (@doc [$($meta:tt)+] $_proto:literal, $hdr:tt $body:tt) => {
        messages!(@parse [$($meta)+] $hdr [] [] [] [] [] $body);
    };

    // Optional `with_limits: field;` header at the start of a message body.
    (@parse $meta:tt [$file:literal, $name:ident, $($lt:lifetime)?, $proto:literal,]
        $opt:tt $rep:tt $msg:tt $lazy:tt $msgs:tt
        [with_limits: $lim:ident; $($rest:tt)*]
    ) => {
        messages!(@parse $meta [$file, $name, $($lt)?, $proto, $lim] $opt $rep $msg $lazy $msgs [$($rest)*]);
    };

    // Base case: all fields parsed.
    (@parse $meta:tt $hdr:tt $opt:tt $rep:tt $msg:tt $lazy:tt $msgs:tt []) => {
        messages!(@emit $meta $hdr $opt $rep $msg $lazy $msgs);
    };

    // Fast path: 4 plain optional scalars at once to keep macro recursion shallow on large schemas.
    (@parse $meta:tt $hdr:tt [$($opt:tt)*] $rep:tt $msg:tt $lazy:tt $msgs:tt [
        $f1:ident : $t1:ty = $n1:literal,
        $f2:ident : $t2:ty = $n2:literal,
        $f3:ident : $t3:ty = $n3:literal,
        $f4:ident : $t4:ty = $n4:literal $(, $($rest:tt)*)?
    ]) => {
        messages!(@parse $meta $hdr [
            $($opt)*
            ($f1, [], $t1, [], $n1, []),
            ($f2, [], $t2, [], $n2, []),
            ($f3, [], $t3, [], $n3, []),
            ($f4, [], $t4, [], $n4, []),
        ] $rep $msg $lazy $msgs [$($($rest)*)?]);
    };

    (@parse $meta:tt $hdr:tt $opt:tt [$($rep:tt)*] $msg:tt $lazy:tt $msgs:tt [
        rep $f:ident $(as $fn:literal)? : $ty:ty = $n:literal $($packed:ident)? $(, $($rest:tt)*)?
    ]) => {
        messages!(@parse $meta $hdr $opt [$($rep)* ($f, [$($fn)?], $ty, $n, [$($packed)?]),] $msg $lazy $msgs [$($($rest)*)?]);
    };

    (@parse $meta:tt $hdr:tt $opt:tt $rep:tt [$($msg:tt)*] $lazy:tt $msgs:tt [
        msg $f:ident $(as $fn:literal)? : $ty:ident = $n:literal $($prop:ident)? $(, $($rest:tt)*)?
    ]) => {
        messages!(@parse $meta $hdr $opt $rep [$($msg)* ($f, [$($fn)?], $ty, $n, [$($prop)?]),] $lazy $msgs [$($($rest)*)?]);
    };

    (@parse $meta:tt $hdr:tt $opt:tt $rep:tt $msg:tt [$($lazy:tt)*] $msgs:tt [
        lazy $f:ident : $ty:ident = $n:literal $(, $($rest:tt)*)?
    ]) => {
        messages!(@parse $meta $hdr $opt $rep $msg [$($lazy)* ($f, $ty, $n),] $msgs [$($($rest)*)?]);
    };

    (@parse $meta:tt $hdr:tt $opt:tt $rep:tt $msg:tt $lazy:tt [$($msgs:tt)*] [
        msgs $f:ident $(as $fn:literal)? : $ty:ident = $n:literal $(, $($rest:tt)*)?
    ]) => {
        messages!(@parse $meta $hdr $opt $rep $msg $lazy [$($msgs)* ($f, [$($fn)?], $ty, $n),] [$($($rest)*)?]);
    };

    (@parse $meta:tt $hdr:tt [$($opt:tt)*] $rep:tt $msg:tt $lazy:tt $msgs:tt [
        $f:ident $(as $fn:literal)? : $ty:ty $(as $wire:ty)? = $n:literal $(=> $def:expr)? $(, $($rest:tt)*)?
    ]) => {
        messages!(@parse $meta $hdr [$($opt)* ($f, [$($fn)?], $ty, [$($wire)?], $n, [$($def)?]),] $rep $msg $lazy $msgs [$($($rest)*)?]);
    };

    (@emit
        [$(#[$meta:meta])+]
        [$file:literal, $name:ident, $($lifetime:lifetime)?, $proto:literal, $($limits_field:ident)?]
        [$(($field:ident, [$($fname:literal)?], $ty:ty, [$($wire:ty)?], $number:literal, [$($default:expr)?]),)*]
        [$(($rfield:ident, [$($rfname:literal)?], $rty:ty, $rnumber:literal, [$($packed:ident)?]),)*]
        [$(($mfield:ident, [$($mfname:literal)?], $mty:ident, $mnumber:literal, [$($propagate:ident)?]),)*]
        [$(($lfield:ident, $lty:ident, $lnumber:literal),)*]
        [$(($sfield:ident, [$($sfname:literal)?], $sty:ident, $snumber:literal),)*]
    ) => {
        $(#[$meta])+
        #[derive(Clone, Copy, PartialEq)]
        pub struct $name$(<$lifetime>)? {
            $(raw: $crate::message::WireSource<$lifetime>,)?
            $($limits_field: $crate::Limits,)?
            $(
                #[doc = concat!("`", proto_field_name!($field $(, $fname)?), "`.")]
                pub $field: scalar_type!($ty $(, $default)?),
            )*
            $($mfield: $crate::message::Submsg<'a>,)*
        }

        impl$(<$lifetime>)? $name$(<$lifetime>)? {
            /// The fields read, as the `.proto` file declares them.
            pub const DEFINITION: $crate::definitions::MessageDefinition =
                $crate::definitions::MessageDefinition {
                    file: $file,
                    name: $proto,
                    fields: &[
                        $(
                            $crate::definitions::FieldDefinition {
                                name: proto_field_name!($field $(, $fname)?),
                                number: $number,
                                proto_type: <scalar_decoder!($ty $(, $wire)?) as $crate::message::FieldValue>::PROTO_TYPE,
                                label: $crate::definitions::Label::Single,
                            },
                        )*
                        $(
                            $crate::definitions::FieldDefinition {
                                name: proto_field_name!($rfield $(, $rfname)?),
                                number: $rnumber,
                                proto_type: repeated_proto_type!($rty $(, $packed)?),
                                label: $crate::definitions::Label::Repeated,
                            },
                        )*
                        $(
                            $crate::definitions::FieldDefinition {
                                name: proto_field_name!($mfield $(, $mfname)?),
                                number: $mnumber,
                                proto_type: <$mty as $crate::message::Decode>::NAME,
                                label: $crate::definitions::Label::Single,
                            },
                        )*
                        $(
                            $crate::definitions::FieldDefinition {
                                name: stringify!($lfield),
                                number: $lnumber,
                                proto_type: <$lty as $crate::message::Decode>::NAME,
                                label: $crate::definitions::Label::Single,
                            },
                        )*
                        $(
                            $crate::definitions::FieldDefinition {
                                name: proto_field_name!($sfield $(, $sfname)?),
                                number: $snumber,
                                proto_type: <$sty as $crate::message::Decode>::NAME,
                                label: $crate::definitions::Label::Repeated,
                            },
                        )*
                    ],
                };

            /// Reads the message from its bytes: the scalar fields at once, the nested and
            /// repeated ones when asked. A scalar field that appears more than once keeps its last
            /// value; repeated singular submessage fields merge across occurrences; unknown fields
            /// are skipped.
            ///
            /// # Errors
            ///
            /// When the bytes are not a protobuf message or a field read here has another
            /// wire type than the definition gives it.
            pub fn decode(message: & $($lifetime)? [u8]) -> Result<Self, $crate::message::MessageError> {
                #[allow(unused_mut)]
                let mut decoded = Self {
                    $(raw: { let message: &$lifetime [u8] = message; $crate::message::WireSource::slice(message) },)?
                    $($limits_field: $crate::Limits::DEFAULT,)?
                    $($field: scalar_value!(missing $(, $default)?),)*
                    $($mfield: $crate::message::Submsg::Absent,)*
                };
                decoded.parse_fields(message)?;
                Ok(decoded)
            }

            $(
                #[allow(dead_code)]
                pub(crate) fn set_merged_raw(&mut self, raw: $crate::message::WireSource<$lifetime>) {
                    self.raw = raw;
                }
            )?

            #[allow(dead_code)]
            pub(crate) fn merge_from(
                &mut self,
                message: & $($lifetime)? [u8],
            ) -> Result<(), $crate::message::MessageError> {
                self.parse_fields(message)
            }

            #[allow(unused_variables)]
            fn parse_fields(
                &mut self,
                message: & $($lifetime)? [u8],
            ) -> Result<(), $crate::message::MessageError> {
                let mut fields = $crate::protobuf::Fields::new(message);
                while let Some(next) = fields.next_with_offset() {
                    let (offset, field) = next.map_err(|(offset, fault)| {
                        $crate::message::MessageError::new($proto, offset, fault)
                    })?;
                    #[allow(unused_variables)]
                    let read = |fault| $crate::message::MessageError::new($proto, offset, fault);
                    match field.number {
                        $(
                            $number => {
                                let value = <scalar_decoder!($ty $(, $wire)?) as $crate::message::FieldValue>::from_value(
                                    field.number,
                                    field.value,
                                ).map_err(read)?;
                                $(let value: $ty = <$ty as From<$wire>>::from(value);)?
                                self.$field = scalar_value!(value $(, $default)?);
                            }
                        )*
                        $(
                            $mnumber => {
                                let bytes = <&[u8] as $crate::message::FieldValue>::from_value(
                                    field.number,
                                    field.value,
                                )
                                .map_err(read)?;
                                self.$mfield = match self.$mfield {
                                    $crate::message::Submsg::Absent => {
                                        $crate::message::Submsg::Single(bytes)
                                    }
                                    _ => $crate::message::Submsg::Merged,
                                };
                            }
                        )*
                        _ => {}
                    }
                }
                Ok(())
            }

            $(
                pub(crate) fn with_limits(mut self, limits: $crate::Limits) -> Self {
                    self.$limits_field = limits;
                    self
                }
            )?

            $(
                #[doc = concat!("The values of `", stringify!($rfield), "`, in order.")]
                #[must_use]
                pub fn $rfield(&self) -> repeated_type!('a, $rty $(, $packed)?) {
                    <repeated_type!('a, $rty $(, $packed)?)>::new($proto, self.raw, $rnumber)
                }
            )*
            $(
                #[doc = concat!("The nested message `", stringify!($mfield), "`, if present.")]
                ///
                /// # Errors
                ///
                /// When the nested message is malformed.
                pub fn $mfield(&self) -> Result<Option<$mty<'a>>, $crate::message::MessageError> {
                    const { assert!($mnumber <= u16::MAX as u32) };
                    match self.$mfield {
                        $crate::message::Submsg::Absent => Ok(None),
                        $crate::message::Submsg::Single(bytes) => {
                            message_decode_nested!(self, bytes, $mty $(, $propagate)?).map(Some)
                        }
                        $crate::message::Submsg::Merged => $crate::message::merge_field(
                            $proto,
                            self.raw,
                            $mnumber,
                            |bytes| message_decode_nested!(self, bytes, $mty $(, $propagate)?),
                            $mty::set_merged_raw,
                            $mty::merge_from,
                        ),
                    }
                }
            )*
            $(
                #[doc = concat!("The nested message `", stringify!($lfield), "`, if present.")]
                ///
                /// # Errors
                ///
                /// When the field has the wrong wire type or the nested message is malformed.
                pub fn $lfield(&self) -> Result<Option<$lty<'a>>, $crate::message::MessageError> {
                    const { assert!($lnumber <= u16::MAX as u32) };
                    $crate::message::merge_field(
                        $proto,
                        self.raw,
                        $lnumber,
                        $lty::decode,
                        $lty::set_merged_raw,
                        $lty::merge_from,
                    )
                }
            )*
            $(
                #[doc = concat!("The nested messages `", stringify!($sfield), "`, in order.")]
                #[must_use]
                pub fn $sfield(&self) -> $crate::message::Submessages<'a, $sty<'a>> {
                    $crate::message::Submessages::new($proto, self.raw, $snumber)
                }
            )*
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
                    $(.field(stringify!($field), &self.$field))*
                    .finish_non_exhaustive()
            }
        }
    };
}
