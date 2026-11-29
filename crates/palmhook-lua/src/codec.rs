//! The `json` and `msgpack` libraries every mod gets.
//!
//! Both encode a Lua value (nil, booleans, numbers, strings, tables and
//! `vec3`) and decode back into Lua values. `json.null` stands for a null.
//! Arrays decode with a marker so that an empty one encodes as `[]` again;
//! `json.array(t)` marks a table the same way.
//!
//! Encoding runs in Rust, outside the instruction budget, so its output is
//! capped at [`MAX_OUTPUT`]. Decoding builds Lua tables, which count against
//! the mod's memory limit, and nests at most [`MAX_DEPTH`] levels.

use std::{cell::RefCell, fmt, io};

use mlua::{Error, Lua, LuaSerdeExt, Table, Value};
use serde::{
    Serialize, Serializer,
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
    ser::{Error as _, SerializeMap, SerializeSeq},
};

use crate::vec3::Vec3;

/// Largest encoded output, in bytes.
pub const MAX_OUTPUT: usize = crate::sandbox::MEMORY_LIMIT;
/// Deepest nesting a decoded value may have.
pub const MAX_DEPTH: usize = 128;

/// A writer that refuses to grow past [`MAX_OUTPUT`].
struct Capped(Vec<u8>);

impl io::Write for Capped {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.0.len() + data.len() > MAX_OUTPUT {
            return Err(io::Error::other(format!(
                "the output would exceed {} MiB",
                MAX_OUTPUT / (1024 * 1024)
            )));
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A Lua value as serde sees it.
///
/// A table is an array when it has the array marker, or when every key is a
/// whole number from 1 up and at least half the slots are used; missing
/// slots become null. Any other non-empty table is a map with its keys
/// sorted, so the output is stable. An empty table is a map. A table that
/// contains itself is refused, as are functions and other values with no
/// data form.
struct Encode<'a> {
    value: &'a Value,
    depth: usize,
    /// The tables being encoded, outermost first.
    path: &'a RefCell<Vec<*const std::ffi::c_void>>,
    /// The marker `json.array` and decoded arrays carry.
    array: &'a Table,
}

impl Encode<'_> {
    fn child<'b>(&'b self, value: &'b Value) -> Encode<'b> {
        Encode {
            value,
            depth: self.depth + 1,
            path: self.path,
            array: self.array,
        }
    }
}

/// Encode `value` with `write`, which serializes into a [`Capped`] buffer.
fn encode_with(
    lua: &Lua,
    value: &Value,
    write: impl FnOnce(&mut Capped, &Encode<'_>) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let path = RefCell::new(Vec::new());
    let array = lua.array_metatable();
    let encode = Encode {
        value,
        depth: 0,
        path: &path,
        array: &array,
    };
    let mut out = Capped(Vec::new());
    write(&mut out, &encode)?;
    Ok(out.0)
}

/// Ordering for map keys: numbers first, then strings, each in order.
fn key_order(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let rank = |value: &Value| match value {
        Value::Integer(_) | Value::Number(_) => 0,
        Value::String(_) => 1,
        _ => 2,
    };
    let number = |value: &Value| match value {
        Value::Integer(i) => *i as f64,
        Value::Number(n) => *n,
        _ => 0.0,
    };
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.as_bytes().cmp(&b.as_bytes()),
        _ => rank(a)
            .cmp(&rank(b))
            .then_with(|| number(a).partial_cmp(&number(b)).unwrap_or(Ordering::Equal)),
    }
}

impl Serialize for Encode<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.value {
            Value::Nil => serializer.serialize_unit(),
            Value::LightUserData(data) if data.0.is_null() => serializer.serialize_unit(),
            Value::Boolean(b) => serializer.serialize_bool(*b),
            Value::Integer(i) => serializer.serialize_i64(*i),
            Value::Number(n) => serializer.serialize_f64(*n),
            Value::String(s) => match s.to_str() {
                Ok(text) => serializer.serialize_str(&text),
                Err(_) => serializer.serialize_bytes(&s.as_bytes()),
            },
            Value::UserData(data) if data.is::<Vec3>() => {
                let v = *data.borrow::<Vec3>().map_err(S::Error::custom)?;
                v.serialize(serializer)
            }
            Value::Table(table) => {
                if self.depth >= MAX_DEPTH {
                    return Err(S::Error::custom(format!(
                        "nested deeper than {MAX_DEPTH} levels"
                    )));
                }
                let pointer = table.to_pointer();
                if self.path.borrow().contains(&pointer) {
                    return Err(S::Error::custom("a table contains itself"));
                }
                self.path.borrow_mut().push(pointer);
                let result = self.table(table, serializer);
                self.path.borrow_mut().pop();
                result
            }
            other => Err(S::Error::custom(format!(
                "cannot encode a {}",
                if matches!(other, Value::UserData(_)) {
                    "userdata value such as an entity"
                } else {
                    other.type_name()
                }
            ))),
        }
    }
}

impl Encode<'_> {
    fn table<S: Serializer>(&self, table: &Table, serializer: S) -> Result<S::Ok, S::Error> {
        let mut pairs = Vec::new();
        for pair in table.pairs::<Value, Value>() {
            pairs.push(pair.map_err(S::Error::custom)?);
        }
        let marked = table.metatable().is_some_and(|meta| &meta == self.array);
        let mut largest = 0_usize;
        let all_indices = pairs.iter().all(|(key, _)| match key {
            Value::Integer(i) if *i >= 1 => {
                largest = largest.max(*i as usize);
                true
            }
            _ => false,
        });
        let is_array = marked || (!pairs.is_empty() && all_indices && largest <= pairs.len() * 2);
        if is_array {
            if !all_indices && !pairs.is_empty() {
                return Err(S::Error::custom(
                    "a table marked as an array has keys that are not 1, 2, 3...",
                ));
            }
            let mut slots = vec![Value::Nil; largest];
            for (key, value) in pairs {
                if let Value::Integer(i) = key {
                    slots[i as usize - 1] = value;
                }
            }
            let mut seq = serializer.serialize_seq(Some(slots.len()))?;
            for value in &slots {
                seq.serialize_element(&self.child(value))?;
            }
            return seq.end();
        }
        for (key, _) in &pairs {
            if !matches!(key, Value::String(_) | Value::Integer(_) | Value::Number(_)) {
                return Err(S::Error::custom(format!(
                    "a table key is a {}; keys must be strings or numbers",
                    key.type_name()
                )));
            }
        }
        pairs.sort_by(|a, b| key_order(&a.0, &b.0));
        let mut map = serializer.serialize_map(Some(pairs.len()))?;
        for (key, value) in &pairs {
            map.serialize_entry(&self.child(key), &self.child(value))?;
        }
        map.end()
    }
}

/// Lua errors raised from a serde callback come back as text; keep only
/// the part that helps the mod author.
fn clean(text: String) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .trim_start_matches("runtime error: ")
        .to_owned()
}

fn encode_json(lua: &Lua, value: &Value, pretty: bool) -> mlua::Result<mlua::String> {
    let bytes = encode_with(lua, value, |out, value| {
        if pretty {
            serde_json::to_writer_pretty(out, value)
        } else {
            serde_json::to_writer(out, value)
        }
        .map_err(|error| clean(error.to_string()))
    })
    .map_err(|error| Error::runtime(format!("json.encode: {error}")))?;
    lua.create_string(bytes)
}

fn encode_msgpack(lua: &Lua, value: &Value) -> mlua::Result<mlua::String> {
    let bytes = encode_with(lua, value, |out, value| {
        value
            .serialize(&mut rmp_serde::Serializer::new(out).with_struct_map())
            .map_err(|error| clean(error.to_string()))
    })
    .map_err(|error| Error::runtime(format!("msgpack.encode: {error}")))?;
    lua.create_string(bytes)
}

/// Builds Lua values straight from a serde deserializer, so no other copy
/// of the data is made and nesting is bounded.
#[derive(Clone, Copy)]
struct Seed<'a> {
    lua: &'a Lua,
    depth: usize,
}

impl Seed<'_> {
    fn nested<E: de::Error>(self) -> Result<Self, E> {
        if self.depth >= MAX_DEPTH {
            return Err(E::custom(format!("nested deeper than {MAX_DEPTH} levels")));
        }
        Ok(Self {
            lua: self.lua,
            depth: self.depth + 1,
        })
    }
}

fn lua_error<E: de::Error>(error: Error) -> E {
    E::custom(crate::sandbox::brief(&error))
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a null, boolean, number, string, array or map")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Boolean(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Integer(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(match i64::try_from(value) {
            Ok(value) => Value::Integer(value),
            Err(_) => Value::Number(value as f64),
        })
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Number(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
        self.visit_bytes(value.as_bytes())
    }

    fn visit_bytes<E: de::Error>(self, value: &[u8]) -> Result<Value, E> {
        self.lua
            .create_string(value)
            .map(Value::String)
            .map_err(lua_error)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(self.lua.null())
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(self.lua.null())
    }

    fn visit_some<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let inner = self.nested()?;
        let table = self.lua.create_table().map_err(lua_error)?;
        table
            .set_metatable(Some(self.lua.array_metatable()))
            .map_err(lua_error)?;
        let mut index = 1_i64;
        while let Some(value) = seq.next_element_seed(inner)? {
            table.raw_set(index, value).map_err(lua_error)?;
            index += 1;
        }
        Ok(Value::Table(table))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let inner = self.nested()?;
        let table = self.lua.create_table().map_err(lua_error)?;
        while let Some(key) = map.next_key_seed(inner)? {
            let value = map.next_value_seed(inner)?;
            if matches!(key, Value::LightUserData(_) | Value::Table(_)) {
                return Err(de::Error::custom("map keys must be strings or numbers"));
            }
            table.raw_set(key, value).map_err(lua_error)?;
        }
        Ok(Value::Table(table))
    }
}

fn decode_json(lua: &Lua, text: &[u8]) -> mlua::Result<Value> {
    let fail = |error: serde_json::Error| Error::runtime(format!("json.decode: {error}"));
    let mut deserializer = serde_json::Deserializer::from_slice(text);
    let value = Seed { lua, depth: 0 }
        .deserialize(&mut deserializer)
        .map_err(fail)?;
    deserializer.end().map_err(fail)?;
    Ok(value)
}

fn decode_msgpack(lua: &Lua, bytes: &[u8]) -> mlua::Result<Value> {
    let mut deserializer = rmp_serde::Deserializer::from_read_ref(bytes);
    Seed { lua, depth: 0 }
        .deserialize(&mut deserializer)
        .map_err(|error| Error::runtime(format!("msgpack.decode: {}", clean(error.to_string()))))
}

/// Mark a table (or a new one) as an array, so it encodes as `[]` even when
/// it is empty.
fn array(lua: &Lua, table: Option<Table>) -> mlua::Result<Table> {
    let table = match table {
        Some(table) => table,
        None => lua.create_table()?,
    };
    table.set_metatable(Some(lua.array_metatable()))?;
    Ok(table)
}

/// Install the global `json` and `msgpack` tables.
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let json = lua.create_table()?;
    json.set("null", lua.null())?;
    json.set(
        "encode",
        lua.create_function(|lua, (value, options): (Value, Option<Table>)| {
            let pretty = match &options {
                Some(options) => options.get::<Option<bool>>("pretty")?.unwrap_or(false),
                None => false,
            };
            encode_json(lua, &value, pretty)
        })?,
    )?;
    json.set(
        "decode",
        lua.create_function(|lua, text: mlua::String| decode_json(lua, &text.as_bytes()))?,
    )?;
    json.set("array", lua.create_function(array)?)?;
    lua.globals().set("json", json)?;

    let msgpack = lua.create_table()?;
    msgpack.set("null", lua.null())?;
    msgpack.set(
        "encode",
        lua.create_function(|lua, value: Value| encode_msgpack(lua, &value))?,
    )?;
    msgpack.set(
        "decode",
        lua.create_function(|lua, bytes: mlua::String| decode_msgpack(lua, &bytes.as_bytes()))?,
    )?;
    msgpack.set("array", lua.create_function(array)?)?;
    lua.globals().set("msgpack", msgpack)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua() -> Lua {
        let lua = Lua::new();
        install(&lua).unwrap();
        crate::vec3::install(&lua).unwrap();
        lua
    }

    #[test]
    fn json_round_trips_and_keeps_arrays_and_nulls() {
        lua()
            .load(
                r#"
                local text = json.encode({ name = "a", list = { 1, 2.5, "x" }, flag = true })
                assert(text == '{"flag":true,"list":[1,2.5,"x"],"name":"a"}', text)
                local value = json.decode('{"a":[],"b":null,"c":{"d":[1,{"e":false}]}}')
                assert(#value.a == 0 and value.b == json.null and value.c.d[2].e == false)
                assert(json.encode(value) == '{"a":[],"b":null,"c":{"d":[1,{"e":false}]}}')
                assert(json.encode({}) == "{}" and json.encode(json.array()) == "[]")
                assert(json.encode(json.array({ 3 })) == "[3]")
                -- A table with list items and named keys keeps both.
                assert(json.encode({ 1, 2, n = 3 }) == '{"1":1,"2":2,"n":3}')
                -- A few missing slots stay an array; very sparse ones become a map.
                assert(json.encode({ 1, nil, 3 }) == "[1,null,3]")
                assert(json.encode({ [1] = 1, [10] = 2 }) == '{"1":1,"10":2}')
                -- Shared (not circular) tables are fine.
                local shared = { 1 }
                assert(json.encode({ a = shared, b = shared }) == '{"a":[1],"b":[1]}')
                assert(json.encode(vec3(1, 2.5, -3)) == '{"x":1.0,"y":2.5,"z":-3.0}')
                assert(json.encode("é\n") == '"é\\n"')
                assert(math.type(json.decode("3")) == "integer" and json.decode("3.5") == 3.5)
                local pretty = json.encode({ a = 1 }, { pretty = true })
                assert(pretty == '{\n  "a": 1\n}', pretty)
                "#,
            )
            .exec()
            .unwrap();
    }

    #[test]
    fn msgpack_round_trips_binary_and_integer_keys() {
        lua()
            .load(
                r#"
                local value = { [1] = "one", [5] = "five", blob = "\0\255", n = -7, f = 0.5 }
                local back = msgpack.decode(msgpack.encode(value))
                assert(back[1] == "one" and back[5] == "five" and back.blob == "\0\255")
                assert(back.n == -7 and math.type(back.n) == "integer" and back.f == 0.5)
                local list = msgpack.decode(msgpack.encode({ 1, 2, 3 }))
                assert(#list == 3 and list[3] == 3)
                local v = msgpack.decode(msgpack.encode(vec3(1, 2, 3)))
                assert(v.x == 1 and v.y == 2 and v.z == 3)
                assert(msgpack.decode(msgpack.encode(msgpack.null)) == msgpack.null)
                "#,
            )
            .exec()
            .unwrap();
    }

    #[test]
    fn bad_input_raises_errors_a_mod_can_catch() {
        let lua = lua();
        let message = |code: &str| {
            let error = lua.load(code).exec().unwrap_err();
            crate::sandbox::brief(&error)
        };
        assert!(message("json.decode('{\"a\":')").starts_with("json.decode:"));
        assert!(message("json.decode('[1] x')").contains("trailing characters"));
        assert!(message("json.encode({ f = pairs })").contains("cannot encode a function"));
        assert!(message("local t = {}; t.t = t; json.encode(t)").contains("contains itself"));
        assert!(message("json.encode({ [true] = 1 })").contains("keys must be strings or numbers"));
        assert!(message("json.encode(json.array({ a = 1 }))").contains("not 1, 2, 3"));
        assert!(message("msgpack.decode('\\193')").starts_with("msgpack.decode:"));
        let deep = format!("json.decode('{}{}')", "[".repeat(200), "]".repeat(200));
        assert!(message(&deep).contains("recursion limit") || message(&deep).contains("deeper"));
        let deep =
            "local t = {}; for i = 1, 200 do t = { t } end; msgpack.decode(msgpack.encode(t))";
        assert!(
            message(deep).contains("deeper than 128"),
            "{}",
            message(deep)
        );
    }

    #[test]
    fn shared_tables_cannot_blow_up_the_output() {
        let lua = lua();
        let error = lua
            .load("local t = { string.rep('x', 64) }; for i = 1, 30 do t = { t, t } end; return json.encode(t)")
            .exec()
            .unwrap_err();
        assert!(
            crate::sandbox::brief(&error).contains("exceed 4 MiB"),
            "{error}"
        );
    }
}
