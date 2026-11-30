use mlua::{Error, Table};

/// One input event for an individual mod's menu, supplied by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuInput {
    Toggle,
    Up,
    Down,
    Select,
    Back,
}

impl MenuInput {
    /// The value mods see in `vi.menu_input`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Up => "up",
            Self::Down => "down",
            Self::Select => "select",
            Self::Back => "back",
        }
    }
}

/// Immutable menu output for a host renderer. The selected row is zero-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuFrame {
    pub title: String,
    pub selected: usize,
    pub rows: Vec<String>,
}

impl MenuFrame {
    /// Check a `vi.show_menu(title, selected, rows)` call.
    pub fn from_lua(title: mlua::String, selected: usize, rows: Table) -> mlua::Result<Self> {
        const MAX_ROWS: usize = 12;
        let size = rows.raw_len();
        if !(1..=MAX_ROWS).contains(&size) || !(1..=size).contains(&selected) {
            return Err(Error::runtime(
                "menu needs 1 to 12 rows and a valid selection",
            ));
        }

        let title = label(title)?;
        let rows = (1..=size)
            .map(|index| label(rows.raw_get(index)?))
            .collect::<mlua::Result<_>>()?;
        Ok(Self {
            title,
            selected: selected - 1,
            rows,
        })
    }
}

fn label(value: mlua::String) -> mlua::Result<String> {
    let value = value.to_str()?;
    if value.len() > 120 || value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(Error::runtime(
            "menu labels must contain 1 to 120 bytes of printable text",
        ));
    }
    Ok(value.to_owned())
}
