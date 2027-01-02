//! The generated prost output lives in `src/gen`, written by
//! `moon run kbve-proto:generate` and committed. It sits inside the package
//! rather than under `schemas/proto` because a path that escapes the package root
//! is not carried by `cargo package`: the tarball would build here and fail
//! for everyone who installed it from the registry.
#![allow(clippy::all)]

include!("gen/mod.rs");

pub use kbve::*;

/// Every schema this crate was generated from, as `buf build` writes a
/// `FileDescriptorSet`. Committed beside `gen/` and checked by the same
/// regeneration, so a reader that walks a message by its descriptor sees the
/// fields the types above have and no others.
pub const DESCRIPTOR_SET: &[u8] = include_bytes!("descriptor.binpb");

/// A ULID in its textual form, which is how JSON carries one.
///
/// The generated `Ulid` holds sixteen bytes, and serde would otherwise write
/// them as an array of numbers -- unreadable, and not what any content file
/// contains. `Ulid` is declared to convert through this type, so JSON sees the
/// twenty-six characters and the wire still carries the bytes.
///
/// Anything that is not a valid ULID decodes to an empty value rather than
/// failing the whole document. A content file with one bad id should lose that
/// id, not the file.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UlidText(String);

impl From<UlidText> for kbve::r#type::v1::Ulid {
    fn from(text: UlidText) -> Self {
        let value = ulid::Ulid::from_string(&text.0)
            .map(|u| u.to_bytes().to_vec())
            .unwrap_or_default();
        Self { value }
    }
}

impl From<kbve::r#type::v1::Ulid> for UlidText {
    fn from(id: kbve::r#type::v1::Ulid) -> Self {
        Self(ulid_text(Some(&id)).unwrap_or_default())
    }
}

/// A ULID's textual form, or `None` when there is not one to render.
///
/// The schema carries a ULID as its sixteen bytes rather than its twenty-six
/// characters, and says the textual encoding belongs at the edges. A registry
/// looked up by a string out of a content file is such an edge, and five of
/// them wanted the same four lines, so the conversion lives beside the type it
/// converts.
///
/// Anything that is not exactly sixteen bytes is not a ULID. It is dropped
/// rather than rendered into something no caller would ever search for.
pub fn ulid_text(id: Option<&kbve::r#type::v1::Ulid>) -> Option<String> {
    let bytes: [u8; 16] = id?.value.as_slice().try_into().ok()?;
    Some(ulid::Ulid::from_bytes(bytes).to_string())
}

/// The gRPC clients and servers, behind the `grpc` feature.
///
/// The tonic plugin writes these to a file per package and, with `no_include`,
/// leaves them unreferenced -- which is the point: an include! inside the
/// message file could not be switched off. The generated code names its
/// messages `super::RedisCommand`, and puts its client and server in nested
/// modules of their own, so `super` is the module holding the include -- which
/// is where the re-export of the package has to go.
///
/// Only the two schemas that declare a service appear here. Adding a service
/// to a schema means adding four lines below; nothing finds it automatically,
/// which is worth knowing before wondering where a new client went.
#[cfg(feature = "grpc")]
pub mod grpc {
    macro_rules! service {
        ($name:ident, $pkg:ident, $file:literal) => {
            pub mod $name {
                mod generated {
                    // Inside the include, `super` is this module rather than
                    // the one below: the generated code puts its client and
                    // server in modules of their own, so the re-export has to
                    // sit beside the include and not one level out.
                    pub use crate::kbve::$pkg::v1::*;
                    include!(concat!("gen/", $file));
                }
                pub use generated::*;
            }
        };
    }

    service!(redis, redis, "kbve/redis/v1/kbve.redis.v1.tonic.rs");
    service!(
        clickhouse,
        clickhouse,
        "kbve/clickhouse/v1/kbve.clickhouse.v1.tonic.rs"
    );
}

/// Rewrites proto enum value names into their numbers, in place.
///
/// Canonical proto JSON writes an enum as its name -- `"WORLD_OBJECT_TYPE_LIGHT"`
/// -- and the generated Rust types hold an `i32` that serde will not accept a
/// string for. Content pipelines emit the canonical form, so the choice is
/// between teaching every loader to read it and asking authors to write
/// numbers. This is the first.
///
/// The rewrite is safe to run over a whole document because a value name
/// carries its enum's name as a prefix, which the linter enforces, so a name
/// that resolves belongs to exactly one enum. Strings that resolve to nothing
/// are left alone -- a ULID looks like an enum name to a regular expression
/// and like nothing at all to a resolver.
pub fn json_enum_names_to_numbers(
    value: &mut serde_json::Value,
    resolve: &dyn Fn(&str) -> Option<i32>,
) {
    match value {
        serde_json::Value::String(name) => {
            if let Some(number) = resolve(name) {
                *value = serde_json::Value::from(number);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                json_enum_names_to_numbers(item, resolve);
            }
        }
        serde_json::Value::Object(fields) => {
            for (_, field) in fields.iter_mut() {
                json_enum_names_to_numbers(field, resolve);
            }
        }
        _ => {}
    }
}

/// Builds a resolver for [`json_enum_names_to_numbers`] from a list of enums.
///
/// ```rust,ignore
/// let resolve = kbve_proto::enum_resolver!(map::WorldObjectType, map::ZoneType);
/// kbve_proto::json_enum_names_to_numbers(&mut value, &resolve);
/// ```
///
/// An enum left off the list is not silently ignored: its names stay strings,
/// and deserialising into an `i32` field then fails with the name in the error.
/// That is the intended failure -- loud, and naming the thing to add.
#[macro_export]
macro_rules! enum_resolver {
    ($($ty:ty),+ $(,)?) => {
        |name: &str| -> Option<i32> {
            $(
                if let Some(value) = <$ty>::from_str_name(name) {
                    return Some(value as i32);
                }
            )+
            None
        }
    };
}

pub mod backup;

/// Short names for buf.gen.yaml, whose plugin options are capped at 8192 bytes.
#[doc(hidden)]
pub use serde::{Deserialize as De, Serialize as Ser};
#[doc(hidden)]
pub use {enum_text as et, json_text as jt};

/// Enum fields as the lowercase value name without its prefix
/// (`VM_STATUS_RUNNING` is `"running"`), the spelling proto-zod's const arrays
/// use. Named in buf.gen.yaml per field, since prost types an enum field `i32`.
pub mod enum_text {
    macro_rules! enum_text {
        ($module:ident, $enum:ty, $prefix:literal) => {
            pub mod $module {
                use serde::{Deserialize, Deserializer, Serializer, de::Error};

                /// The lowercase name of `value`, if it is one of the enum's.
                pub fn name(value: i32) -> Option<String> {
                    let e = <$enum>::try_from(value).ok()?;
                    Some(
                        e.as_str_name()
                            .trim_start_matches($prefix)
                            .to_ascii_lowercase(),
                    )
                }

                /// The value named `name`, if any.
                pub fn value(name: &str) -> Option<i32> {
                    let full = format!("{}{}", $prefix, name.to_ascii_uppercase());
                    <$enum>::from_str_name(&full).map(|e| e as i32)
                }

                pub fn serialize<S: Serializer>(v: &i32, s: S) -> Result<S::Ok, S::Error> {
                    match name(*v) {
                        Some(n) => s.serialize_str(&n),
                        None => s.serialize_i32(*v),
                    }
                }

                pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
                    let text = String::deserialize(d)?;
                    value(&text).ok_or_else(|| {
                        D::Error::custom(format!("unknown {}: {text:?}", stringify!($module)))
                    })
                }

                pub mod option {
                    use serde::{Deserialize, Deserializer, Serializer};

                    pub fn serialize<S: Serializer>(
                        v: &Option<i32>,
                        s: S,
                    ) -> Result<S::Ok, S::Error> {
                        match v {
                            Some(v) => super::serialize(v, s),
                            None => s.serialize_none(),
                        }
                    }

                    pub fn deserialize<'de, D: Deserializer<'de>>(
                        d: D,
                    ) -> Result<Option<i32>, D::Error> {
                        #[derive(Deserialize)]
                        struct Wrap(#[serde(deserialize_with = "super::deserialize")] i32);
                        Ok(Option::<Wrap>::deserialize(d)?.map(|w| w.0))
                    }
                }
            }
        };
    }

    enum_text!(vm_status, crate::kbve::vm::v1::VmStatus, "VM_STATUS_");
    enum_text!(vnc_action, crate::kbve::vm::v1::VncAction, "VNC_ACTION_");
    enum_text!(
        machine_kind,
        crate::kbve::vm::v1::MachineKind,
        "MACHINE_KIND_"
    );
    enum_text!(
        machine_status,
        crate::kbve::vm::v1::MachineStatus,
        "MACHINE_STATUS_"
    );
    enum_text!(
        endpoint_status,
        crate::kbve::vm::v1::EndpointStatus,
        "ENDPOINT_STATUS_"
    );
    enum_text!(
        endpoint_visibility,
        crate::kbve::vm::v1::EndpointVisibility,
        "ENDPOINT_VISIBILITY_"
    );
    enum_text!(
        currency_kind,
        crate::kbve::wallet::v1::CurrencyKind,
        "CURRENCY_KIND_"
    );
    enum_text!(
        source_kind,
        crate::kbve::wallet::v1::SourceKind,
        "SOURCE_KIND_"
    );
    enum_text!(
        reward_kind,
        crate::kbve::wallet::v1::RewardKind,
        "REWARD_KIND_"
    );
    enum_text!(
        coupon_status,
        crate::kbve::wallet::v1::CouponStatus,
        "COUPON_STATUS_"
    );
    enum_text!(
        listing_status,
        crate::kbve::wallet::v1::ListingStatus,
        "LISTING_STATUS_"
    );
    enum_text!(
        bid_status,
        crate::kbve::wallet::v1::BidStatus,
        "BID_STATUS_"
    );
    enum_text!(
        fulfillment,
        crate::kbve::wallet::v1::Fulfillment,
        "FULFILLMENT_"
    );
    enum_text!(
        catalog_status,
        crate::kbve::wallet::v1::CatalogStatus,
        "CATALOG_STATUS_"
    );
    enum_text!(
        order_status,
        crate::kbve::wallet::v1::OrderStatus,
        "ORDER_STATUS_"
    );
    enum_text!(
        purchase_result,
        crate::kbve::wallet::v1::PurchaseResult,
        "PURCHASE_RESULT_"
    );
    enum_text!(
        item_state,
        crate::kbve::wallet::v1::ItemState,
        "ITEM_STATE_"
    );
    enum_text!(
        contract_status,
        crate::kbve::wallet::v1::ContractStatus,
        "CONTRACT_STATUS_"
    );
    enum_text!(
        milestone_status,
        crate::kbve::wallet::v1::MilestoneStatus,
        "MILESTONE_STATUS_"
    );
    enum_text!(
        contract_role,
        crate::kbve::wallet::v1::ContractRole,
        "CONTRACT_ROLE_"
    );
    enum_text!(
        contract_event_kind,
        crate::kbve::wallet::v1::ContractEventKind,
        "CONTRACT_EVENT_KIND_"
    );
    enum_text!(
        upstream_state,
        crate::kbve::platform::v1::UpstreamState,
        "UPSTREAM_STATE_"
    );
}

/// String fields that carry JSON on the wire, named in buf.gen.yaml per field.
pub mod json_text {
    /// The shape [`object`] fields publish in their JSON Schema.
    pub type Object = serde_json::Map<String, serde_json::Value>;

    /// A string that the JSON may also spell as a number.
    pub mod text_or_number {
        use serde::{Deserialize, Deserializer, Serializer, de::Error};

        pub fn serialize<S: Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
            s.serialize_str(v)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
            match serde_json::Value::deserialize(d)? {
                serde_json::Value::String(t) => Ok(t),
                serde_json::Value::Number(n) => Ok(n.to_string()),
                other => Err(D::Error::custom(format!(
                    "expected a string or number, got {other}"
                ))),
            }
        }
    }

    /// A JSON object's text, written as the object; empty text and null are `{}`.
    pub mod object {
        use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error, ser};

        pub fn serialize<S: Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
            if v.is_empty() {
                return serde_json::Map::new().serialize(s);
            }
            serde_json::from_str::<serde_json::Value>(v)
                .map_err(ser::Error::custom)?
                .serialize(s)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
            match serde_json::Value::deserialize(d)? {
                serde_json::Value::Null => Ok("{}".into()),
                v @ serde_json::Value::Object(_) => Ok(v.to_string()),
                other => Err(D::Error::custom(format!("expected an object, got {other}"))),
            }
        }
    }

    /// Any JSON's text, written as the JSON; empty text and null are `{}`. For a
    /// field meant to be an object whose service reports a wrong one itself.
    pub mod value {
        use serde::{Deserialize, Deserializer, Serializer};

        pub fn serialize<S: Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
            super::object::serialize(v, s)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
            Ok(match serde_json::Value::deserialize(d)? {
                serde_json::Value::Null => "{}".into(),
                v => v.to_string(),
            })
        }
    }

    /// JSON text held as a string, written as the JSON itself; null is unset.
    pub mod option {
        use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error, ser};

        pub fn serialize<S: Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
            match v {
                Some(text) => serde_json::from_str::<serde_json::Value>(text)
                    .map_err(ser::Error::custom)?
                    .serialize(s),
                None => s.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
            match serde_json::Value::deserialize(d)? {
                serde_json::Value::Null => Ok(None),
                v => serde_json::to_string(&v)
                    .map(Some)
                    .map_err(D::Error::custom),
            }
        }
    }
}

/// Canonical proto3 JSON, read and written through [`DESCRIPTOR_SET`].
///
/// Only the spelling [`to_value`](json::to_value) writes is read: the proto's
/// field names, enum value names, integers as numbers. proto3 JSON also allows
/// lowerCamelCase, enum numbers and quoted integers, which proto-zod refuses,
/// so this refuses them too. A null reads as the field's default. The serde
/// derives on the generated types predate this and write enums as numbers.
#[cfg(feature = "json")]
pub mod json {
    use std::sync::OnceLock;

    use prost::{Message, Name};
    use prost_reflect::{
        DescriptorPool, DynamicMessage, Kind, MessageDescriptor, SerializeOptions,
    };
    use serde_json::Value;

    #[derive(Debug)]
    pub enum Error {
        UnknownMessage(String),
        NotCanonical(String),
        Json(serde_json::Error),
        Decode(prost::DecodeError),
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::UnknownMessage(name) => write!(f, "{name} is not in the descriptor set"),
                Self::NotCanonical(why) => write!(f, "{why}"),
                Self::Json(e) => write!(f, "{e}"),
                Self::Decode(e) => write!(f, "{e}"),
            }
        }
    }

    impl std::error::Error for Error {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            match self {
                Self::UnknownMessage(_) | Self::NotCanonical(_) => None,
                Self::Json(e) => Some(e),
                Self::Decode(e) => Some(e),
            }
        }
    }

    pub fn pool() -> &'static DescriptorPool {
        static POOL: OnceLock<DescriptorPool> = OnceLock::new();
        POOL.get_or_init(|| {
            DescriptorPool::decode(super::DESCRIPTOR_SET)
                .expect("kbve-proto's descriptor set is what buf wrote")
        })
    }

    fn descriptor<T: Name>() -> Result<MessageDescriptor, Error> {
        let name = T::full_name();
        pool()
            .get_message_by_name(&name)
            .ok_or(Error::UnknownMessage(name))
    }

    fn canonical(desc: &MessageDescriptor, value: &Value, at: &str) -> Result<(), Error> {
        let Value::Object(fields) = value else {
            return Err(Error::NotCanonical(format!("{at} is not an object")));
        };
        for (key, value) in fields {
            let here = format!("{at}.{key}");
            let field = desc
                .get_field_by_name(key)
                .ok_or_else(|| Error::NotCanonical(format!("{here} is not a field")))?;
            match value {
                Value::Null => {}
                Value::Array(items) if field.is_list() => {
                    for (i, item) in items.iter().enumerate() {
                        one(&field.kind(), item, &format!("{here}[{i}]"))?;
                    }
                }
                Value::Object(entries) if field.is_map() => {
                    let Kind::Message(entry) = field.kind() else {
                        unreachable!("a map field's kind is its entry message")
                    };
                    let value_kind = entry.map_entry_value_field().kind();
                    for (k, v) in entries {
                        one(&value_kind, v, &format!("{here}.{k}"))?;
                    }
                }
                _ if field.is_list() || field.is_map() => {
                    return Err(Error::NotCanonical(format!("{here} is not a list or map")));
                }
                _ => one(&field.kind(), value, &here)?,
            }
        }
        Ok(())
    }

    fn one(kind: &Kind, value: &Value, at: &str) -> Result<(), Error> {
        let bad = |what: &str| Err(Error::NotCanonical(format!("{at} is not {what}")));
        match (kind, value) {
            (Kind::Message(m), _) => canonical(m, value, at),
            (Kind::Enum(_), Value::String(_)) => Ok(()),
            (Kind::Enum(_), _) => bad("an enum value name"),
            (
                Kind::Int32
                | Kind::Sint32
                | Kind::Sfixed32
                | Kind::Uint32
                | Kind::Fixed32
                | Kind::Int64
                | Kind::Sint64
                | Kind::Sfixed64
                | Kind::Uint64
                | Kind::Fixed64,
                Value::Number(_),
            ) => Ok(()),
            (
                Kind::Int32
                | Kind::Sint32
                | Kind::Sfixed32
                | Kind::Uint32
                | Kind::Fixed32
                | Kind::Int64
                | Kind::Sint64
                | Kind::Sfixed64
                | Kind::Uint64
                | Kind::Fixed64,
                _,
            ) => bad("a number"),
            _ => Ok(()),
        }
    }

    pub fn from_value<T: Message + Name + Default>(value: serde_json::Value) -> Result<T, Error> {
        let desc = descriptor::<T>()?;
        canonical(&desc, &value, "")?;
        let dynamic = DynamicMessage::deserialize(desc, value).map_err(Error::Json)?;
        dynamic.transcode_to().map_err(Error::Decode)
    }

    pub fn from_str<T: Message + Name + Default>(text: &str) -> Result<T, Error> {
        from_value(serde_json::from_str(text).map_err(Error::Json)?)
    }

    pub fn to_value<T: Message + Name>(message: &T) -> Result<serde_json::Value, Error> {
        let mut dynamic = DynamicMessage::new(descriptor::<T>()?);
        dynamic.transcode_from(message).map_err(Error::Decode)?;
        let options = SerializeOptions::new()
            .use_proto_field_name(true)
            .skip_default_fields(false)
            .stringify_64_bit_integers(false);
        dynamic
            .serialize_with_options(serde_json::value::Serializer, &options)
            .map_err(Error::Json)
    }
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExamples;
