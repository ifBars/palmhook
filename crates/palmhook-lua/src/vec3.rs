//! `vec3`: a position or direction as one Lua value.
//!
//! A `vec3` is immutable, so a value a mod keeps cannot change under it.
//! It has `x`, `y` and `z` fields, the arithmetic operators and the methods
//! below. Natives that take or return a position or a direction use it.

use mlua::{AnyUserData, Error, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// The `vec3` a Lua value holds, if it holds one.
    pub fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::UserData(data) => data.borrow::<Self>().ok().map(|v| *v),
            _ => None,
        }
    }

    /// A new Lua value. It is serializable, so `json.encode` writes it as
    /// `{"x":..,"y":..,"z":..}`.
    pub fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        lua.create_ser_userdata(self).map(Value::UserData)
    }

    fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Self::new(f(self.x), f(self.y), f(self.z))
    }

    fn zip(self, other: Self, f: impl Fn(f64, f64) -> f64) -> Self {
        Self::new(f(self.x, other.x), f(self.y, other.y), f(self.z, other.z))
    }

    fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
}

/// Whether a Lua value is a `vec3`.
pub fn is_vec3(value: &Value) -> bool {
    matches!(value, Value::UserData(data) if data.is::<Vec3>())
}

/// A number, whether Lua holds it as an integer or a float.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

fn type_name(value: &Value) -> &'static str {
    if is_vec3(value) {
        "vec3"
    } else {
        value.type_name()
    }
}

fn operand_error(operation: &str, a: &Value, b: &Value) -> Error {
    Error::runtime(format!(
        "cannot {operation} {} and {}",
        type_name(a),
        type_name(b)
    ))
}

fn vec3_argument(method: &str, value: &Value) -> mlua::Result<Vec3> {
    Vec3::from_value(value).ok_or_else(|| {
        Error::runtime(format!(
            "vec3:{method} needs a vec3, got {}",
            type_name(value)
        ))
    })
}

/// A number with at most three decimals and no trailing zeros.
fn short(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

impl UserData for Vec3 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("x", |_, this| Ok(this.x));
        fields.add_field_method_get("y", |_, this| Ok(this.y));
        fields.add_field_method_get("z", |_, this| Ok(this.z));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("length", |_, this, ()| Ok(this.length()));
        methods.add_method("length_squared", |_, this, ()| Ok(this.dot(*this)));
        methods.add_method("normalized", |lua, this, ()| {
            let length = this.length();
            let unit = if length > 0.0 {
                this.map(|c| c / length)
            } else {
                Vec3::new(0.0, 0.0, 0.0)
            };
            unit.into_lua(lua)
        });
        methods.add_method("dot", |_, this, other: Value| {
            Ok(this.dot(vec3_argument("dot", &other)?))
        });
        methods.add_method("cross", |lua, this, other: Value| {
            let o = vec3_argument("cross", &other)?;
            Vec3::new(
                this.y * o.z - this.z * o.y,
                this.z * o.x - this.x * o.z,
                this.x * o.y - this.y * o.x,
            )
            .into_lua(lua)
        });
        methods.add_method("distance", |_, this, other: Value| {
            let o = vec3_argument("distance", &other)?;
            Ok(this.zip(o, |a, b| a - b).length())
        });
        methods.add_method("distance_2d", |_, this, other: Value| {
            let o = vec3_argument("distance_2d", &other)?;
            Ok((this.x - o.x).hypot(this.y - o.y))
        });
        methods.add_method("lerp", |lua, this, (other, t): (Value, Value)| {
            let o = vec3_argument("lerp", &other)?;
            let t =
                number(&t).ok_or_else(|| Error::runtime("vec3:lerp(other, t) needs a number t"))?;
            this.zip(o, |a, b| a + (b - a) * t).into_lua(lua)
        });
        methods.add_method("unpack", |_, this, ()| Ok((this.x, this.y, this.z)));

        methods.add_meta_function(MetaMethod::Add, |lua, (a, b): (Value, Value)| {
            match (Vec3::from_value(&a), Vec3::from_value(&b)) {
                (Some(a), Some(b)) => a.zip(b, |a, b| a + b).into_lua(lua),
                _ => Err(operand_error("add", &a, &b)),
            }
        });
        methods.add_meta_function(MetaMethod::Sub, |lua, (a, b): (Value, Value)| {
            match (Vec3::from_value(&a), Vec3::from_value(&b)) {
                (Some(a), Some(b)) => a.zip(b, |a, b| a - b).into_lua(lua),
                _ => Err(operand_error("subtract", &a, &b)),
            }
        });
        methods.add_meta_function(MetaMethod::Mul, |lua, (a, b): (Value, Value)| {
            match (
                Vec3::from_value(&a),
                Vec3::from_value(&b),
                number(&a),
                number(&b),
            ) {
                (Some(a), Some(b), _, _) => a.zip(b, |a, b| a * b).into_lua(lua),
                (Some(v), None, _, Some(n)) | (None, Some(v), Some(n), _) => {
                    v.map(|c| c * n).into_lua(lua)
                }
                _ => Err(operand_error("multiply", &a, &b)),
            }
        });
        methods.add_meta_function(MetaMethod::Div, |lua, (a, b): (Value, Value)| {
            match (Vec3::from_value(&a), Vec3::from_value(&b), number(&b)) {
                (Some(a), Some(b), _) => a.zip(b, |a, b| a / b).into_lua(lua),
                (Some(v), None, Some(n)) => v.map(|c| c / n).into_lua(lua),
                _ => Err(operand_error("divide", &a, &b)),
            }
        });
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            this.map(|c| -c).into_lua(lua)
        });
        methods.add_meta_function(MetaMethod::Eq, |_, (a, b): (AnyUserData, AnyUserData)| {
            Ok(match (a.borrow::<Vec3>(), b.borrow::<Vec3>()) {
                (Ok(a), Ok(b)) => *a == *b,
                _ => false,
            })
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!(
                "vec3({}, {}, {})",
                short(this.x),
                short(this.y),
                short(this.z)
            ))
        });
        methods.add_meta_method(MetaMethod::NewIndex, |_, _, (key, _): (Value, Value)| {
            Err::<(), _>(Error::runtime(format!(
                "a vec3 cannot be changed (tried to set {}); make a new one with vec3(x, y, z)",
                key.to_string().unwrap_or_else(|_| "a field".into())
            )))
        });
    }
}

/// Install the global `vec3(x, y, z)` constructor.
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let constructor = lua.create_function(|lua, (x, y, z): (Value, Value, Value)| {
        let mut xyz = [0.0; 3];
        for (slot, (axis, value)) in xyz.iter_mut().zip([("x", &x), ("y", &y), ("z", &z)]) {
            *slot = number(value).ok_or_else(|| {
                Error::runtime(format!(
                    "vec3(x, y, z) needs three numbers; {axis} is {}",
                    type_name(value)
                ))
            })?;
        }
        Vec3::new(xyz[0], xyz[1], xyz[2]).into_lua(lua)
    })?;
    lua.globals().set("vec3", constructor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua() -> Lua {
        let lua = Lua::new();
        install(&lua).unwrap();
        lua
    }

    #[test]
    fn arithmetic_fields_and_methods() {
        lua()
            .load(
                r#"
                local a, b = vec3(1, 2, 3), vec3(4, 6, 3)
                assert(a.x == 1 and a.y == 2 and a.z == 3)
                assert(b - a == vec3(3, 4, 0))
                assert(a + b == vec3(5, 8, 6))
                assert(a * 2 == vec3(2, 4, 6) and 2 * a == a * 2)
                assert(a * b == vec3(4, 12, 9))
                assert(b / 2 == vec3(2, 3, 1.5))
                assert(-a == vec3(-1, -2, -3))
                assert((b - a):length() == 5 and a:distance(b) == 5)
                assert(a:distance_2d(b) == 5 and a:length_squared() == 14)
                assert(vec3(0, 3, 4):normalized() == vec3(0, 0.6, 0.8))
                assert(vec3(0, 0, 0):normalized() == vec3(0, 0, 0))
                assert(a:dot(b) == 25)
                assert(vec3(1, 0, 0):cross(vec3(0, 1, 0)) == vec3(0, 0, 1))
                assert(a:lerp(b, 0.5) == vec3(2.5, 4, 3))
                local x, y, z = a:unpack()
                assert(x == 1 and y == 2 and z == 3)
                assert(tostring(vec3(1.5, -0.0001, 120)) == "vec3(1.5, 0, 120)")
                assert(a ~= b and a == vec3(1, 2, 3))
                "#,
            )
            .exec()
            .unwrap();
    }

    #[test]
    fn mistakes_explain_themselves() {
        let lua = lua();
        let message = |code: &str| {
            let error = lua.load(code).exec().unwrap_err();
            crate::sandbox::brief(&error)
        };
        assert!(message("local v = vec3(1, 2, 3); v.x = 4").contains("a vec3 cannot be changed"));
        assert!(message("vec3(1, 'two', 3)").contains("y is string"));
        assert!(message("vec3(1, 2)").contains("z is nil"));
        assert!(message("return vec3(1, 2, 3) + 1").contains("cannot add vec3 and integer"));
        assert!(message("return vec3(1, 2, 3):dot(5)").contains("vec3:dot needs a vec3"));
    }
}
