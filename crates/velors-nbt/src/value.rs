//! The NBT value model, shared by both wire variants.

use std::collections::BTreeMap;

/// NBT tag type ids, per the Bedrock/Java tag numbering.
pub mod tag {
    /// End of a compound.
    pub const END: u8 = 0;
    /// Signed 8-bit.
    pub const BYTE: u8 = 1;
    /// Signed 16-bit.
    pub const SHORT: u8 = 2;
    /// Signed 32-bit.
    pub const INT: u8 = 3;
    /// Signed 64-bit.
    pub const LONG: u8 = 4;
    /// 32-bit float.
    pub const FLOAT: u8 = 5;
    /// 64-bit float.
    pub const DOUBLE: u8 = 6;
    /// Length-prefixed byte array.
    pub const BYTE_ARRAY: u8 = 7;
    /// Length-prefixed UTF-8 string.
    pub const STRING: u8 = 8;
    /// Homogeneous list.
    pub const LIST: u8 = 9;
    /// Named-tag map.
    pub const COMPOUND: u8 = 10;
    /// Length-prefixed i32 array.
    pub const INT_ARRAY: u8 = 11;
    /// Length-prefixed i64 array.
    pub const LONG_ARRAY: u8 = 12;
}

/// An NBT value.
///
/// Compounds keep keys sorted (`BTreeMap`) so encoding is deterministic — the
/// same logical tag always produces identical bytes, which matters for the
/// StartGame block-palette checksum and for save-diffing.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `TAG_Byte`.
    Byte(i8),
    /// `TAG_Short`.
    Short(i16),
    /// `TAG_Int`.
    Int(i32),
    /// `TAG_Long`.
    Long(i64),
    /// `TAG_Float`.
    Float(f32),
    /// `TAG_Double`.
    Double(f64),
    /// `TAG_Byte_Array`.
    ByteArray(Vec<u8>),
    /// `TAG_String`.
    String(String),
    /// `TAG_List` — homogeneous; the element tag id is tracked for empty lists.
    List(List),
    /// `TAG_Compound`.
    Compound(Compound),
    /// `TAG_Int_Array`.
    IntArray(Vec<i32>),
    /// `TAG_Long_Array`.
    LongArray(Vec<i64>),
}

/// A named-tag map.
pub type Compound = BTreeMap<String, Value>;

/// A homogeneous NBT list: an element tag id plus its items.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    /// Tag id of the elements (`tag::END` only when empty).
    pub element_tag: u8,
    /// The list items; every item must have tag id [`List::element_tag`].
    pub items: Vec<Value>,
}

impl List {
    /// An empty list of the given element type.
    pub fn empty(element_tag: u8) -> Self {
        Self {
            element_tag,
            items: Vec::new(),
        }
    }

    /// Builds a list from items, inferring the element tag from the first item.
    pub fn of(items: Vec<Value>) -> Self {
        let element_tag = items.first().map_or(tag::END, Value::tag_id);
        Self { element_tag, items }
    }
}

impl Value {
    /// The tag id of this value.
    pub fn tag_id(&self) -> u8 {
        match self {
            Self::Byte(_) => tag::BYTE,
            Self::Short(_) => tag::SHORT,
            Self::Int(_) => tag::INT,
            Self::Long(_) => tag::LONG,
            Self::Float(_) => tag::FLOAT,
            Self::Double(_) => tag::DOUBLE,
            Self::ByteArray(_) => tag::BYTE_ARRAY,
            Self::String(_) => tag::STRING,
            Self::List(_) => tag::LIST,
            Self::Compound(_) => tag::COMPOUND,
            Self::IntArray(_) => tag::INT_ARRAY,
            Self::LongArray(_) => tag::LONG_ARRAY,
        }
    }

    /// Borrows this value as a compound, if it is one.
    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Self::Compound(c) => Some(c),
            _ => None,
        }
    }

    /// Borrows this value as a string, if it is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    /// Reads this value as an integer, widening any integral tag.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Byte(v) => Some(i64::from(*v)),
            Self::Short(v) => Some(i64::from(*v)),
            Self::Int(v) => Some(i64::from(*v)),
            Self::Long(v) => Some(*v),
            _ => None,
        }
    }
}

/// Convenience builder for a compound literal.
///
/// ```
/// # use velors_nbt::{compound, Value};
/// let tag = compound! { "name" => Value::String("velors".into()), "n" => Value::Int(3) };
/// assert_eq!(tag.len(), 2);
/// ```
#[macro_export]
macro_rules! compound {
    ( $( $key:expr => $value:expr ),* $(,)? ) => {{
        let mut map = $crate::Compound::new();
        $( map.insert(::std::string::String::from($key), $value); )*
        map
    }};
}
