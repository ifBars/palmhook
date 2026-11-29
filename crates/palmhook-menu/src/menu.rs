//! The menu's model: pages of items, a page stack, selection and scrolling.
//! It knows nothing about the game or about drawing; [`Menu::view`] gives
//! the renderer what to show and [`Menu::command`] returns what the user
//! did for the features to carry out.

/// What an item does.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A non-selectable section header inside a page.
    Header,
    /// Opens another page.
    Submenu(&'static str),
    /// On or off.
    Toggle(bool),
    /// Runs once when selected.
    Action,
    /// A number between `min` and `max`, changed by `step` with left/right.
    Slider {
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        decimals: u8,
    },
    /// One of several options, changed with left/right; selecting runs it.
    Choice { options: Vec<String>, index: usize },
    /// Shown but not usable; the description says why.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: &'static str,
    pub label: String,
    pub kind: Kind,
    pub description: String,
}

impl Item {
    pub fn new(id: &'static str, label: &str, kind: Kind, description: &str) -> Item {
        Item {
            id,
            label: label.into(),
            kind,
            description: description.into(),
        }
    }

    pub fn header(label: &str) -> Item {
        Item::new("", label, Kind::Header, "")
    }

    fn selectable(&self) -> bool {
        !matches!(self.kind, Kind::Header)
    }
}

#[derive(Clone, Debug)]
pub struct Page {
    pub id: &'static str,
    pub title: String,
    pub items: Vec<Item>,
}

/// What the user did, for the features to apply.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Toggled(&'static str, bool),
    Activated(&'static str),
    /// A slider's new value.
    Value(&'static str, f32),
    /// A choice's new index (changed with left/right).
    Chose(&'static str, usize),
    /// A choice was selected (confirmed) at this index.
    Confirmed(&'static str, usize),
    Opened,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    NextTab,
    PreviousTab,
}

#[derive(Clone, Copy, Debug)]
struct Place {
    page: usize,
    selected: usize,
    top: usize,
}

pub struct Menu {
    pub title: String,
    pages: Vec<Page>,
    stack: Vec<Place>,
    pub open: bool,
    /// Rows shown at once.
    pub visible_rows: usize,
}

/// A row as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct RowView {
    pub label: String,
    pub kind: Kind,
    pub selected: bool,
}

/// Everything the renderer needs for one picture.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: String,
    pub tabs: Vec<String>,
    pub active_tab: Option<usize>,
    pub page_title: String,
    pub rows: Vec<RowView>,
    /// 1-based position of the selection among selectable items, and their count.
    pub counter: (usize, usize),
    /// Rows hidden above and below.
    pub more_above: bool,
    pub more_below: bool,
    pub description: Option<(String, String)>,
    /// Whether there is a page to go back to.
    pub nested: bool,
}

impl Menu {
    /// `pages[0]` is the root; its submenu items are the tabs.
    pub fn new(title: &str, pages: Vec<Page>) -> Menu {
        assert!(!pages.is_empty(), "a menu needs a root page");
        let mut menu = Menu {
            title: title.into(),
            pages,
            stack: Vec::new(),
            open: false,
            visible_rows: 11,
        };
        menu.stack.push(menu.place(0));
        menu
    }

    fn place(&self, page: usize) -> Place {
        let selected = self.pages[page]
            .items
            .iter()
            .position(Item::selectable)
            .unwrap_or(0);
        Place {
            page,
            selected,
            top: 0,
        }
    }

    fn page_index(&self, id: &str) -> Option<usize> {
        self.pages.iter().position(|p| p.id == id)
    }

    pub fn page(&self, id: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.id == id)
    }

    /// The item with this id on any page.
    pub fn item_mut(&mut self, id: &str) -> Option<&mut Item> {
        self.pages
            .iter_mut()
            .flat_map(|p| p.items.iter_mut())
            .find(|i| i.id == id)
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.pages
            .iter()
            .flat_map(|p| p.items.iter())
            .find(|i| i.id == id)
    }

    /// Replace one page's items (for lists that change, such as saved places).
    pub fn set_items(&mut self, page: &str, items: Vec<Item>) {
        let Some(index) = self.page_index(page) else {
            return;
        };
        self.pages[index].items = items;
        for place in self.stack.iter_mut().filter(|p| p.page == index) {
            let items = &self.pages[index].items;
            let last = items.len().saturating_sub(1);
            place.selected = place.selected.min(last);
            if !items.get(place.selected).is_some_and(Item::selectable) {
                place.selected = items.iter().position(Item::selectable).unwrap_or(0);
            }
            place.top = place.top.min(place.selected);
        }
    }

    fn current(&self) -> Place {
        *self.stack.last().expect("root place")
    }

    fn current_mut(&mut self) -> &mut Place {
        self.stack.last_mut().expect("root place")
    }

    fn tabs(&self) -> Vec<(String, usize)> {
        self.pages[0]
            .items
            .iter()
            .filter_map(|i| match i.kind {
                Kind::Submenu(id) => Some((i.label.clone(), self.page_index(id)?)),
                _ => None,
            })
            .collect()
    }

    fn active_tab(&self) -> Option<usize> {
        let page = self.stack.get(1)?.page;
        self.tabs().iter().position(|(_, p)| *p == page)
    }

    pub fn command(&mut self, command: Command) -> Vec<Event> {
        if command == Command::Toggle {
            self.open = !self.open;
            return vec![if self.open {
                Event::Opened
            } else {
                Event::Closed
            }];
        }
        if !self.open {
            return Vec::new();
        }
        match command {
            Command::Up => self.step(-1),
            Command::Down => self.step(1),
            Command::Left => return self.adjust(-1),
            Command::Right => return self.adjust(1),
            Command::Select => return self.select(),
            Command::Back => {
                if self.stack.len() > 1 {
                    self.stack.pop();
                } else {
                    self.open = false;
                    return vec![Event::Closed];
                }
            }
            Command::NextTab => self.switch_tab(1),
            Command::PreviousTab => self.switch_tab(-1),
            Command::Toggle => unreachable!(),
        }
        Vec::new()
    }

    fn step(&mut self, by: isize) {
        let place = self.current();
        let items = &self.pages[place.page].items;
        let n = items.len() as isize;
        if n == 0 {
            return;
        }
        let mut at = place.selected as isize;
        for _ in 0..n {
            at = (at + by).rem_euclid(n);
            if items[at as usize].selectable() {
                break;
            }
        }
        let rows = self.visible_rows;
        let place = self.current_mut();
        place.selected = at as usize;
        // Keep a header directly above the selection in view.
        if place.selected < place.top {
            place.top = place.selected;
        } else if place.selected >= place.top + rows {
            place.top = place.selected + 1 - rows;
        }
        let page = place.page;
        let selected = place.selected;
        if selected > 0
            && selected == self.current().top
            && !self.pages[page].items[selected - 1].selectable()
        {
            self.current_mut().top -= 1;
        }
    }

    fn selected_item_mut(&mut self) -> Option<&mut Item> {
        let place = self.current();
        self.pages[place.page].items.get_mut(place.selected)
    }

    fn adjust(&mut self, by: i32) -> Vec<Event> {
        let Some(item) = self.selected_item_mut() else {
            return Vec::new();
        };
        let id = item.id;
        match &mut item.kind {
            Kind::Slider {
                value,
                min,
                max,
                step,
                ..
            } => {
                let next = (*value + *step * by as f32).clamp(*min, *max);
                if next != *value {
                    *value = next;
                    return vec![Event::Value(id, next)];
                }
            }
            Kind::Choice { options, index } if !options.is_empty() => {
                *index = (*index as i64 + i64::from(by)).rem_euclid(options.len() as i64) as usize;
                return vec![Event::Chose(id, *index)];
            }
            Kind::Toggle(on) => {
                let want = by > 0;
                if *on != want {
                    *on = want;
                    return vec![Event::Toggled(id, want)];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn select(&mut self) -> Vec<Event> {
        let Some(item) = self.selected_item_mut() else {
            return Vec::new();
        };
        let id = item.id;
        match &mut item.kind {
            Kind::Submenu(page) => {
                let page = *page;
                if let Some(index) = self.page_index(page) {
                    let place = self.place(index);
                    self.stack.push(place);
                }
                Vec::new()
            }
            Kind::Toggle(on) => {
                *on = !*on;
                vec![Event::Toggled(id, *on)]
            }
            Kind::Action => vec![Event::Activated(id)],
            Kind::Choice { index, .. } => vec![Event::Confirmed(id, *index)],
            Kind::Slider { value, .. } => vec![Event::Value(id, *value)],
            Kind::Header | Kind::Unavailable => Vec::new(),
        }
    }

    fn switch_tab(&mut self, by: isize) {
        let tabs = self.tabs();
        if tabs.is_empty() {
            return;
        }
        let next = match self.active_tab() {
            Some(i) => (i as isize + by).rem_euclid(tabs.len() as isize) as usize,
            None if by > 0 => 0,
            None => tabs.len() - 1,
        };
        self.stack.truncate(1);
        let place = self.place(tabs[next].1);
        self.stack.push(place);
        // The root's selection follows the tab.
        let root_index = self.pages[0].items.iter().position(
            |i| matches!(i.kind, Kind::Submenu(id) if self.page_index(id) == Some(tabs[next].1)),
        );
        if let Some(i) = root_index {
            self.stack[0].selected = i;
        }
    }

    pub fn view(&self) -> View {
        let place = self.current();
        let page = &self.pages[place.page];
        let rows: Vec<RowView> = page
            .items
            .iter()
            .enumerate()
            .skip(place.top)
            .take(self.visible_rows)
            .map(|(i, item)| RowView {
                label: item.label.clone(),
                kind: item.kind.clone(),
                selected: i == place.selected,
            })
            .collect();
        let selectable: Vec<usize> = page
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.selectable())
            .map(|(n, _)| n)
            .collect();
        let position = selectable
            .iter()
            .position(|&n| n == place.selected)
            .map_or(0, |p| p + 1);
        let description = page
            .items
            .get(place.selected)
            .filter(|i| !i.description.is_empty())
            .map(|i| (i.label.to_uppercase(), i.description.clone()));
        View {
            title: self.title.clone(),
            tabs: self.tabs().into_iter().map(|(t, _)| t).collect(),
            active_tab: self.active_tab(),
            page_title: page.title.clone(),
            more_above: place.top > 0,
            more_below: place.top + self.visible_rows < page.items.len(),
            rows,
            counter: (position, selectable.len()),
            description,
            nested: self.stack.len() > 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Menu {
        let root = Page {
            id: "root",
            title: "Main".into(),
            items: vec![
                Item::new("player", "Player", Kind::Submenu("player"), ""),
                Item::new("world", "World", Kind::Submenu("world"), ""),
            ],
        };
        let player = Page {
            id: "player",
            title: "Player".into(),
            items: vec![
                Item::header("Health"),
                Item::new("god", "God mode", Kind::Toggle(false), "Ignore damage."),
                Item::new("heal", "Restore health", Kind::Action, ""),
                Item::header("Wanted"),
                Item::new(
                    "wanted",
                    "Wanted level",
                    Kind::Slider {
                        value: 0.0,
                        min: 0.0,
                        max: 5.0,
                        step: 1.0,
                        decimals: 0,
                    },
                    "",
                ),
            ],
        };
        let world = Page {
            id: "world",
            title: "World".into(),
            items: vec![Item::new(
                "weather",
                "Weather",
                Kind::Choice {
                    options: vec!["Clear".into(), "Rain".into()],
                    index: 0,
                },
                "",
            )],
        };
        Menu::new("Mod menu", vec![root, player, world])
    }

    #[test]
    fn closed_menu_ignores_everything_but_toggle() {
        let mut menu = sample();
        assert!(menu.command(Command::Down).is_empty());
        assert_eq!(menu.command(Command::Toggle), vec![Event::Opened]);
        assert!(menu.open);
    }

    #[test]
    fn navigation_skips_headers_and_wraps() {
        let mut menu = sample();
        menu.command(Command::Toggle);
        menu.command(Command::Select); // into Player
        let v = menu.view();
        assert_eq!(v.page_title, "Player");
        assert!(v.rows[1].selected, "first selectable, under its header");
        assert_eq!(v.counter, (1, 3));
        menu.command(Command::Down);
        menu.command(Command::Down); // over the Wanted header
        assert_eq!(menu.view().counter, (3, 3));
        menu.command(Command::Down); // wraps past the top header
        assert_eq!(menu.view().counter, (1, 3));
        menu.command(Command::Up);
        assert_eq!(menu.view().counter, (3, 3));
    }

    #[test]
    fn toggles_sliders_and_choices_report_events() {
        let mut menu = sample();
        menu.command(Command::Toggle);
        menu.command(Command::Select);
        assert_eq!(
            menu.command(Command::Select),
            vec![Event::Toggled("god", true)]
        );
        assert_eq!(
            menu.command(Command::Left),
            vec![Event::Toggled("god", false)]
        );
        menu.command(Command::Down);
        assert_eq!(
            menu.command(Command::Select),
            vec![Event::Activated("heal")]
        );
        menu.command(Command::Down);
        assert_eq!(
            menu.command(Command::Right),
            vec![Event::Value("wanted", 1.0)]
        );
        assert_eq!(
            menu.command(Command::Left),
            vec![Event::Value("wanted", 0.0)]
        );
        assert!(menu.command(Command::Left).is_empty(), "clamped at min");
        menu.command(Command::NextTab);
        assert_eq!(menu.view().page_title, "World");
        assert_eq!(
            menu.command(Command::Left),
            vec![Event::Chose("weather", 1)]
        );
        assert_eq!(
            menu.command(Command::Select),
            vec![Event::Confirmed("weather", 1)]
        );
    }

    #[test]
    fn tabs_follow_the_root_and_back_closes_at_the_root() {
        let mut menu = sample();
        menu.command(Command::Toggle);
        assert_eq!(menu.view().tabs, vec!["Player", "World"]);
        assert_eq!(menu.view().active_tab, None);
        menu.command(Command::NextTab);
        assert_eq!(menu.view().active_tab, Some(0));
        menu.command(Command::PreviousTab);
        assert_eq!(menu.view().active_tab, Some(1));
        menu.command(Command::Back);
        assert_eq!(menu.view().page_title, "Main");
        assert_eq!(
            menu.view().counter,
            (2, 2),
            "root selection follows the tab"
        );
        assert_eq!(menu.command(Command::Back), vec![Event::Closed]);
        assert!(!menu.open);
    }

    #[test]
    fn long_pages_scroll() {
        let mut menu = sample();
        menu.visible_rows = 3;
        menu.command(Command::Toggle);
        menu.command(Command::Select);
        for _ in 0..2 {
            menu.command(Command::Down);
        }
        let v = menu.view();
        assert!(v.more_above);
        assert_eq!(v.rows.len(), 3);
        assert!(v.rows.last().unwrap().selected);
        assert_eq!(
            v.rows[1].kind,
            Kind::Header,
            "the slider's header stays in view"
        );
    }
}
