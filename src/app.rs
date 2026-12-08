//! Application state and key handling.
//!
//! Every screen is a view: a filterable list on the left and, on the right, the
//! sections its `detail` function returns for the selected item. What a view
//! contains is up to Luau; this is only the windowing.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::{Function, IntoLuaMulti, MultiValue, Table, Value};
use ratatui::crossterm::event::KeyEvent;
use ratatui::widgets::{ListState, TableState};

use crate::db::Db;
use crate::fuzzy::{self, Fuzzy};
use crate::keys;
use crate::mouse::{Areas, Clicks};
use crate::script::{Action, Event, Invocation, Outcome, Page, Pick, Script, Target};
use crate::view::{self, Content, Row, Section, Width, printable};
use crate::zoxide;

/// Full-screen scrollable text: a diff or a log.
pub struct Pager {
    pub title: String,
    pub lines: Vec<String>,
    pub scroll: usize,
    /// Colour added and removed lines.
    pub diff: bool,
}

/// The open action menu. Groups open as further levels of it.
pub struct Menu {
    title: String,
    root: Vec<Rc<Action>>,
    /// The groups gone into, with each one's position in the level above.
    path: Vec<(usize, Rc<Action>)>,
    /// Typed after `/`; searches this level and everything below.
    pub filter: Option<String>,
    pub visible: Vec<MenuEntry>,
    pub list: ListState,
    context: Table,
}

/// A line of the menu.
pub struct MenuEntry {
    /// Preceded by group names when found by filtering.
    pub label: String,
    pub action: Rc<Action>,
}

impl Menu {
    /// The entries of the level shown.
    pub fn level(&self) -> &[Rc<Action>] {
        self.path
            .last()
            .and_then(|(_, group)| group.children())
            .unwrap_or(&self.root)
    }

    pub fn title(&self) -> String {
        let mut title = self.title.clone();
        for (_, group) in &self.path {
            title = format!("{title} › {}", printable(&group.label));
        }
        title
    }

    fn update(&mut self, fuzzy: &Fuzzy) {
        fn leaves(actions: &[Rc<Action>], prefix: &str, found: &mut Vec<MenuEntry>) {
            for action in actions {
                let label = format!("{prefix}{}", action.label);
                match action.children() {
                    Some(children) => leaves(children, &format!("{label} › "), found),
                    None => found.push(MenuEntry {
                        label,
                        action: action.clone(),
                    }),
                }
            }
        }
        let filter = self.filter.as_deref().unwrap_or_default();
        self.visible = if filter.is_empty() {
            self.level()
                .iter()
                .map(|action| MenuEntry {
                    label: action.label.clone(),
                    action: action.clone(),
                })
                .collect()
        } else {
            let pattern = fuzzy::pattern(filter);
            let mut found = Vec::new();
            leaves(self.level(), "", &mut found);
            found.retain(|e| fuzzy.find(&pattern, &e.label).is_some());
            found
        };
        self.list.select(Some(0));
    }

    /// Go into a group of the level shown.
    fn enter(&mut self, group: Rc<Action>, fuzzy: &Fuzzy) {
        let position = self.level().iter().position(|a| Rc::ptr_eq(a, &group));
        self.path.push((position.unwrap_or(0), group));
        self.filter = None;
        self.update(fuzzy);
    }

    /// Back to the level above; false if this is the first.
    fn leave(&mut self, fuzzy: &Fuzzy) -> bool {
        let Some((position, _)) = self.path.pop() else {
            return false;
        };
        self.update(fuzzy);
        self.list.select(Some(position));
        true
    }

    /// The action to run for an entry, named after the groups it is in.
    fn invocation(&self, entry: usize) -> Option<Invocation> {
        let entry = self.visible.get(entry)?;
        let mut label = String::new();
        for (_, group) in &self.path {
            label = format!("{label}{} › ", group.label);
        }
        label.push_str(&entry.label);
        Some(Invocation {
            action: Rc::new(entry.action.renamed(label)),
            context: self.context.clone(),
        })
    }
}

/// A fuzzy-searched list over the view, best matches first.
pub struct Picker {
    pick: Pick,
    pub filter: String,
    /// Indices into the lines, ranked.
    pub matches: Vec<usize>,
    pub selected: usize,
    /// First row shown; kept by the renderer.
    pub offset: usize,
}

impl Picker {
    pub fn title(&self) -> &str {
        &self.pick.title
    }

    pub fn line(&self, index: usize) -> &str {
        &self.pick.lines[index]
    }

    pub fn total(&self) -> usize {
        self.pick.lines.len()
    }

    fn apply_filter(&mut self, fuzzy: &Fuzzy) {
        let all = 0..self.pick.lines.len();
        self.matches = if self.filter.is_empty() {
            all.collect()
        } else {
            let pattern = fuzzy::pattern(&self.filter);
            let mut scored: Vec<(u32, usize, usize)> = all
                .filter_map(|i| {
                    let line = &self.pick.lines[i];
                    Some((fuzzy.score(&pattern, line)?, line.len(), i))
                })
                .collect();
            // Equal scores favour the shorter path.
            scored.sort_by_key(|&(score, len, i)| (std::cmp::Reverse(score), len, i));
            scored.into_iter().map(|(_, _, i)| i).collect()
        };
        self.selected = 0;
        self.offset = 0;
    }

    pub fn step(&mut self, step: isize) {
        let last = self.matches.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(step).min(last);
    }
}

/// A filterable list of rows: the left pane, or a section of the detail.
#[derive(Default)]
pub struct Listing {
    pub rows: Vec<Row>,
    pub filter: String,
    /// Indices into `rows` that match `filter`.
    pub matches: Vec<usize>,
    pub state: TableState,
}

impl Listing {
    pub fn selected(&self) -> Option<&Row> {
        let index = *self.matches.get(self.state.selected()?)?;
        self.rows.get(index)
    }

    /// Put exact matches first, then select the first row.
    fn apply_filter(&mut self, fuzzy: &Fuzzy) {
        let pattern = fuzzy::pattern(&self.filter);
        self.matches = (0..self.rows.len())
            .filter(|&i| fuzzy.find(&pattern, &self.rows[i].filter).is_some())
            .collect();
        if !self.filter.is_empty() {
            self.matches.sort_by_key(|&i| {
                let row = &self.rows[i];
                if row.filter == self.filter || row.id == self.filter {
                    0
                } else if row
                    .filter
                    .rsplit_once('/')
                    .is_some_and(|(_, name)| name == self.filter)
                {
                    1
                } else {
                    2
                }
            });
        }
        self.state = TableState::default().with_selected((!self.matches.is_empty()).then_some(0));
    }

    fn select_id(&mut self, id: &str) -> bool {
        let position = self.matches.iter().position(|&i| self.rows[i].id == id);
        if position.is_some() {
            self.state.select(position);
        }
        position.is_some()
    }

    fn step(&mut self, step: isize) {
        if let Some(last) = self.matches.len().checked_sub(1) {
            let current = self.state.selected().unwrap_or(0);
            self.state
                .select(Some(current.saturating_add_signed(step).min(last)));
        }
    }
}

pub struct SectionView {
    pub section: Section,
    /// Only for list sections.
    pub list: Option<Listing>,
}

#[derive(Default)]
pub struct ViewState {
    pub name: String,
    pub title: String,
    /// Width of the list, in percent.
    pub split: u16,
    pub columns: Vec<Width>,
    pub list: Listing,
    pub sections: Vec<SectionView>,
    /// The focused section, by id; `None` is the list.
    pub focus: Option<String>,
    loaded: bool,
    /// Whether the user chose the selection, so new items shouldn't move it.
    moved: bool,
    wanted: Option<String>,
    /// The item `sections` describe.
    detail_for: Option<String>,
    stale: bool,
}

impl ViewState {
    fn section_index(&self) -> Option<usize> {
        let id = self.focus.as_deref()?;
        self.sections
            .iter()
            .position(|s| s.list.is_some() && s.section.id == id)
    }

    pub fn focused_section(&self) -> Option<&SectionView> {
        self.section_index().map(|i| &self.sections[i])
    }

    /// The list that keys act on.
    fn focused(&mut self) -> &mut Listing {
        match self.section_index() {
            Some(i) => self.sections[i].list.as_mut().unwrap(),
            None => &mut self.list,
        }
    }

    /// Select an item of the list or of a section; `pane` 0 is the list.
    pub fn listing(&mut self, pane: usize) -> Option<&mut Listing> {
        match pane.checked_sub(1) {
            None => Some(&mut self.list),
            Some(i) => self.sections.get_mut(i)?.list.as_mut(),
        }
    }

    pub fn focus_pane(&mut self, pane: usize) {
        self.focus = pane
            .checked_sub(1)
            .and_then(|i| self.sections.get(i))
            .filter(|s| s.list.is_some())
            .map(|s| s.section.id.clone());
    }

    /// Called after the list selection was moved by the user.
    pub fn moved(&mut self) {
        self.moved = true;
    }
}

pub struct App {
    pub areas: Areas,
    pub clicks: Clicks,
    pub script: Script,
    db: Rc<Db>,
    pub views: Vec<ViewState>,
    pub current: usize,
    pub menu: Option<Menu>,
    pub picker: Option<Picker>,
    /// Whether typed characters go to the focused section's filter.
    pub editing_filter: bool,
    /// An action for the main loop to run with the UI suspended.
    pub pending: Option<Invocation>,
    pub fuzzy: Fuzzy,
    pub pager: Option<Pager>,
    pub message: Option<String>,
    flash: Option<(String, Instant)>,
    home: Option<PathBuf>,
    /// Set when the user asks to leave the shell in a directory.
    pub chosen: Option<PathBuf>,
    pub quit: bool,
}

/// Which modes apply, narrowest first.
type Modes = Vec<String>;

fn field(table: &Table, name: &str) -> Option<String> {
    match table.get::<Value>(name) {
        Ok(Value::String(s)) => Some(s.to_string_lossy()),
        Ok(Value::Integer(n)) => Some(n.to_string()),
        Ok(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

impl App {
    pub fn new(script: Script, db: Rc<Db>) -> Self {
        let views = script
            .views()
            .into_iter()
            .map(|name| ViewState {
                title: name.clone(),
                name,
                split: 40,
                ..ViewState::default()
            })
            .collect();
        Self {
            areas: Areas::default(),
            clicks: Clicks::default(),
            script,
            db,
            views,
            current: 0,
            menu: None,
            picker: None,
            editing_filter: false,
            pending: None,
            fuzzy: Fuzzy::new(),
            pager: None,
            message: None,
            flash: None,
            home: std::env::home_dir(),
            chosen: None,
            quit: false,
        }
    }

    /// Open the first screen, with `filter` already typed.
    pub fn start(&mut self, view: Option<&str>, filter: String) {
        let index = match view {
            Some(name) => self.view_index(name),
            None => (!self.views.is_empty()).then_some(0),
        };
        let Some(index) = index else {
            self.message = Some(match view {
                Some(name) => format!("no view named {name}"),
                None => "no views".into(),
            });
            return self.settle();
        };
        self.views[index].list.filter = filter;
        self.show(index);
        self.settle();
    }

    fn view_index(&self, name: &str) -> Option<usize> {
        self.views.iter().position(|v| v.name == name)
    }

    pub fn view(&self) -> Option<&ViewState> {
        self.views.get(self.current)
    }

    pub fn view_mut(&mut self) -> Option<&mut ViewState> {
        self.views.get_mut(self.current)
    }

    fn show(&mut self, index: usize) {
        self.current = index;
        self.editing_filter = false;
        if !std::mem::replace(&mut self.views[index].loaded, true) {
            let name = self.views[index].name.clone();
            self.hook(&name, "load", None);
        }
    }

    /// A function of a view, by field name.
    fn function(&self, view: &str, name: &str) -> Option<(Table, Function)> {
        let table = self.script.view(view)?;
        let function = table.get::<Option<Function>>(name).ok()??;
        Some((table, function))
    }

    fn call(
        &mut self,
        function: &Function,
        context: Option<&Table>,
        args: impl IntoLuaMulti,
    ) -> Option<MultiValue> {
        self.script.set_filter(
            self.views
                .get(self.current)
                .map_or("", |v| v.list.filter.as_str()),
        );
        match self.script.call(function, context, args) {
            Ok(values) => Some(values),
            Err(e) => {
                self.script.report(&e);
                None
            }
        }
    }

    /// `load`, `reload` or `after`, as `fn(view, selected_item)`.
    fn hook(&mut self, view: &str, name: &str, item: Option<Table>) -> bool {
        let Some((table, function)) = self.function(view, name) else {
            return false;
        };
        self.call(&function, item.as_ref(), (table, item.clone()));
        true
    }

    // ---- what scripts ask for -----------------------------------------------

    /// Carry out what scripts asked for, until nothing more comes of it.
    pub fn settle(&mut self) {
        // A script that keeps asking for more must not hang the UI.
        for _ in 0..50 {
            let events = self.script.events();
            if events.is_empty() {
                self.sync();
                let events = self.script.events();
                if events.is_empty() {
                    return;
                }
                events.into_iter().for_each(|e| self.apply(e));
            } else {
                events.into_iter().for_each(|e| self.apply(e));
            }
        }
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::Set(view) => self.set_items(&view),
            Event::Refresh(view, id) => self.refresh_rows(&view, id.as_deref()),
            Event::Show(view, filter) => match self.view_index(&view) {
                Some(index) => {
                    if let Some(filter) = filter {
                        let view = &mut self.views[index];
                        view.focus = None;
                        view.list.filter = filter;
                        view.list.apply_filter(&self.fuzzy);
                        view.stale = true;
                    }
                    self.show(index);
                }
                None => self.message = Some(format!("no view named {view}")),
            },
            Event::Select(view, id) => {
                if let Some(index) = self.view_index(&view) {
                    let view = &mut self.views[index];
                    view.focus = None;
                    view.moved = true;
                    if !view.list.filter.is_empty() {
                        view.list.filter.clear();
                        view.list.apply_filter(&self.fuzzy);
                    }
                    if !view.list.select_id(&id) {
                        view.wanted = Some(id);
                    }
                }
            }
            Event::Message(text) => {
                self.message = Some(printable(&text.replace('\n', " ")));
            }
            Event::Flash(text) => self.show_flash(&text),
            Event::Copy(text) => {
                if copy_to_clipboard(&text) {
                    self.show_flash(&format!("copied {text}"));
                } else {
                    self.message = Some("no clipboard tool found".into());
                }
            }
            Event::Page(Page { title, text, diff }) => {
                self.pager = Some(Pager {
                    title: printable(&title),
                    lines: text.lines().map(printable).collect(),
                    scroll: 0,
                    diff,
                });
            }
            Event::Pick(pick) => {
                let mut picker = Picker {
                    pick,
                    filter: String::new(),
                    matches: Vec::new(),
                    selected: 0,
                    offset: 0,
                };
                picker.apply_filter(&self.fuzzy);
                self.menu = None;
                self.message = None;
                self.picker = Some(picker);
            }
            Event::Command(name) => {
                self.command(&name);
            }
            Event::Cd(path) => self.chosen = Some(path),
            Event::Quit => self.quit = true,
        }
    }

    fn row(&mut self, view: &str, item: Table, index: usize) -> Row {
        let id = field(&item, "id")
            .or_else(|| field(&item, "dir"))
            .unwrap_or_else(|| index.to_string());
        let cells = self
            .function(view, "row")
            .and_then(|(_, row)| self.call(&row, Some(&item), item.clone()))
            .and_then(|values| match values.into_iter().next() {
                Some(Value::Table(cells)) => {
                    view::cells(&cells).map_err(|e| self.script.report(&e)).ok()
                }
                _ => None,
            })
            .unwrap_or_else(|| vec![view::cell_of(&id)]);
        let filter = self
            .function(view, "filter")
            .and_then(|(_, filter)| self.call(&filter, Some(&item), item.clone()))
            .and_then(|values| match values.into_iter().next() {
                Some(Value::String(s)) => Some(printable(&s.to_string_lossy())),
                _ => None,
            })
            .unwrap_or_else(|| view::text(&cells));
        Row {
            id,
            cells,
            filter,
            item,
        }
    }

    fn set_items(&mut self, name: &str) {
        let (Some(index), Some(table)) = (self.view_index(name), self.script.view(name)) else {
            return;
        };
        let items: Vec<Table> = table
            .get::<Table>("items")
            .and_then(|items| items.sequence_values().collect())
            .unwrap_or_else(|e| {
                self.script.report(&e);
                Vec::new()
            });
        let rows = items
            .into_iter()
            .enumerate()
            .map(|(i, item)| self.row(name, item, i))
            .collect();
        let columns = table
            .get::<Option<Table>>("columns")
            .and_then(view::columns)
            .unwrap_or_else(|e| {
                self.script.report(&e);
                Vec::new()
            });
        let view = &mut self.views[index];
        view.title = printable(&field(&table, "title").unwrap_or_else(|| name.to_string()));
        view.split = field(&table, "split")
            .and_then(|n| n.parse().ok())
            .unwrap_or(40)
            .clamp(10, 90);
        view.columns = columns;
        let selected = view.list.selected().map(|r| r.id.clone());
        let offset = view.list.state.offset();
        view.list.rows = rows;
        view.list.apply_filter(&self.fuzzy);
        let wanted = view.wanted.take();
        if let Some(id) = wanted {
            if !view.list.select_id(&id) {
                view.wanted = Some(id);
            }
        } else if let Some(id) = selected.filter(|_| view.moved)
            && view.list.select_id(&id)
        {
            *view.list.state.offset_mut() = offset;
        }
        view.stale = true;
    }

    fn refresh_rows(&mut self, name: &str, id: Option<&str>) {
        let Some(index) = self.view_index(name) else {
            return;
        };
        let wanted: Vec<(usize, Table)> = self.views[index]
            .list
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| id.is_none_or(|id| r.id == id))
            .map(|(i, r)| (i, r.item.clone()))
            .collect();
        for (i, item) in wanted {
            let row = self.row(name, item, i);
            self.views[index].list.rows[i] = row;
        }
        let view = &mut self.views[index];
        if id.is_none() || view.detail_for.as_deref() == id {
            view.stale = true;
        }
    }

    // ---- the detail pane ------------------------------------------------------

    /// Rebuild the current view's detail if the selection or the data changed.
    fn sync(&mut self) {
        let Some(view) = self.views.get(self.current) else {
            return;
        };
        let selected = view.list.selected().map(|r| (r.id.clone(), r.item.clone()));
        let id = selected.as_ref().map(|(id, _)| id.as_str());
        let same = id == view.detail_for.as_deref();
        if same && !view.stale {
            return;
        }
        let name = view.name.clone();
        let sections = selected
            .as_ref()
            .map_or_else(Vec::new, |(_, item)| self.detail(&name, item));
        let view = &mut self.views[self.current];
        let mut old = std::mem::take(&mut view.sections);
        view.detail_for = selected.map(|(id, _)| id);
        view.stale = false;
        if !same {
            old.clear();
            view.focus = None;
            self.editing_filter = false;
        }
        view.sections = sections
            .into_iter()
            .map(|mut section| {
                let list = match &mut section.content {
                    Content::List { rows, .. } => {
                        let mut list = Listing {
                            rows: std::mem::take(rows),
                            ..Listing::default()
                        };
                        // Keep the filter and the selection across reloads.
                        let before = old
                            .iter()
                            .find(|s| s.section.id == section.id)
                            .and_then(|s| s.list.as_ref());
                        if let Some(before) = before {
                            list.filter.clone_from(&before.filter);
                        }
                        list.apply_filter(&self.fuzzy);
                        if let Some(before) = before
                            && let Some(row) = before.selected()
                        {
                            if !list.select_id(&row.id) {
                                list.step(before.state.selected().unwrap_or(0) as isize);
                            }
                            *list.state.offset_mut() = before.state.offset();
                        }
                        Some(list)
                    }
                    Content::Text(_) => None,
                };
                SectionView { section, list }
            })
            .collect();
        if view.section_index().is_none() {
            view.focus = None;
        }
    }

    fn detail(&mut self, name: &str, item: &Table) -> Vec<Section> {
        let Some((_, function)) = self.function(name, "detail") else {
            return Vec::new();
        };
        let Some(values) = self.call(&function, Some(item), item.clone()) else {
            return Vec::new();
        };
        let result = match values.into_iter().next() {
            Some(Value::Table(sections)) => view::sections(&sections),
            _ => Ok(Vec::new()),
        };
        result.unwrap_or_else(|e| {
            self.script.report(&e);
            Vec::new()
        })
    }

    // ---- input ----------------------------------------------------------------

    fn modes(&self) -> Modes {
        let owned = |modes: &[&str]| modes.iter().map(|m| m.to_string()).collect();
        if self.pager.is_some() {
            owned(&["pager"])
        } else if let Some(menu) = &self.menu {
            owned(&[if menu.filter.is_some() {
                "menu_filter"
            } else {
                "menu"
            }])
        } else if self.picker.is_some() {
            owned(&["picker"])
        } else if self.editing_filter {
            owned(&["section_filter", "global"])
        } else if let Some(view) = self.view() {
            match view.focused_section() {
                Some(section) => vec![
                    format!("{}.{}", view.name, section.section.id),
                    "sections".into(),
                    "global".into(),
                ],
                None => vec![view.name.clone(), "list".into(), "global".into()],
            }
        } else {
            owned(&["list", "global"])
        }
    }

    pub fn bindings(&self) -> Vec<crate::script::Binding> {
        let modes = self.modes();
        let modes: Vec<&str> = modes.iter().map(String::as_str).collect();
        self.script.bindings(&modes)
    }

    pub fn on_key(&mut self, event: KeyEvent) {
        if let Some(key) = keys::name(event) {
            self.input(&key);
        }
    }

    /// A key or mouse gesture, by name.
    pub fn input(&mut self, key: &str) {
        self.dispatch(key);
        self.settle();
    }

    fn dispatch(&mut self, key: &str) {
        let modes = self.modes();
        let mode = modes[0].as_str();
        if self.pager.is_none() {
            self.message = None;
        }
        // A menu entry's own key comes before any binding.
        if mode == "menu"
            && let Some(c) = keys::typed(key)
            && self.choose_key(c)
        {
            return;
        }
        let names: Vec<&str> = modes.iter().map(String::as_str).collect();
        let handled = match self.script.binding(&names, key).map(|b| b.target) {
            Some(Target::Command(name)) => {
                self.command(&name);
                true
            }
            Some(Target::Entry(keys)) => {
                self.run_entry(&keys);
                true
            }
            Some(Target::Function {
                function,
                terminal,
                pause,
                quit,
            }) => {
                let context = self.context().map(|(context, _)| context);
                if terminal {
                    if let Some(context) = context {
                        let action = Rc::new(Action::bound(key, function, pause, quit));
                        self.pending = Some(Invocation { action, context });
                    }
                    true
                } else {
                    self.script
                        .set_filter(self.view().map_or("", |v| v.list.filter.as_str()));
                    !self.script.call_binding(&function, context.as_ref()).pass
                }
            }
            None => false,
        };
        if handled {
            return;
        }
        // Whatever is left may be typing; ctrl-c must always get out.
        if key == "ctrl-c" {
            self.quit = true;
        } else if let Some(c) = keys::typed(key) {
            self.edit_filter(Some(c));
        } else if key == "backspace" {
            self.edit_filter(None);
        }
    }

    /// Add a character to the active filter, or remove one.
    fn edit_filter(&mut self, c: Option<char>) {
        let edit = |text: &mut String| match c {
            Some(c) => text.push(c),
            None => {
                text.pop();
            }
        };
        if self.pager.is_some() {
        } else if let Some(menu) = self.menu.as_mut() {
            if let Some(text) = menu.filter.as_mut() {
                edit(text);
                self.filter_menu();
            }
        } else if let Some(picker) = self.picker.as_mut() {
            edit(&mut picker.filter);
            picker.apply_filter(&self.fuzzy);
        } else if let Some(view) = self.views.get_mut(self.current) {
            // In a section, characters are hotkeys until `filter` is asked for.
            if view.focus.is_none() || self.editing_filter {
                if view.focus.is_none() {
                    view.moved = false;
                }
                let list = view.focused();
                edit(&mut list.filter);
                list.apply_filter(&self.fuzzy);
            }
        }
    }

    fn clear_filter(&mut self) {
        if let Some(menu) = self.menu.as_mut() {
            if let Some(text) = menu.filter.as_mut() {
                text.clear();
                self.filter_menu();
            }
        } else if let Some(picker) = self.picker.as_mut() {
            picker.filter.clear();
            picker.apply_filter(&self.fuzzy);
        } else if let Some(view) = self.views.get_mut(self.current) {
            if view.focus.is_none() {
                view.moved = false;
            }
            let list = view.focused();
            list.filter.clear();
            list.apply_filter(&self.fuzzy);
        }
    }

    // ---- commands ---------------------------------------------------------------

    /// A built-in command.
    pub fn command(&mut self, name: &str) {
        // Commands may depend on the sections of a selection made just now.
        self.sync();
        match name {
            "up" => self.step(-1),
            "down" => self.step(1),
            "page_up" => self.step(if self.pager.is_some() { -20 } else { -10 }),
            "page_down" => self.step(if self.pager.is_some() { 20 } else { 10 }),
            "top" => self.step(isize::MIN),
            "bottom" => self.step(isize::MAX),
            "back" => self.back(),
            "quit" => self.quit = true,
            "confirm" => {
                if self.menu.is_some() {
                    self.run_selected();
                } else if let Some(picker) = &self.picker {
                    match picker.pick.enter.clone() {
                        Some(keys) => self.run_entry(&keys),
                        None => self.open_menu(),
                    }
                } else {
                    self.editing_filter = false;
                }
            }
            "actions" => {
                if self.pager.is_none() && self.menu.is_none() {
                    self.open_menu();
                }
            }
            "open" => match self.menu.as_ref() {
                // In a menu it only goes into groups; it never runs anything.
                Some(menu) => {
                    let selected = menu.list.selected().and_then(|i| menu.visible.get(i));
                    if let Some(index) = selected
                        .filter(|e| e.action.children().is_some())
                        .and(menu.list.selected())
                    {
                        self.choose_entry(index);
                    }
                }
                None => self.open(),
            },
            "next_pane" => self.cycle_pane(1),
            "prev_pane" => self.cycle_pane(-1),
            "filter" => {
                if let Some(menu) = self.menu.as_mut() {
                    menu.filter.get_or_insert_default();
                } else if self.view().is_some_and(|v| v.focus.is_some()) {
                    self.editing_filter = true;
                }
            }
            "clear_filter" => self.clear_filter(),
            "next_view" => {
                if !self.views.is_empty() {
                    self.switch((self.current + 1) % self.views.len());
                }
            }
            "reload" => self.reload(),
            "cd" => self.choose(),
            _ => {
                if let Some(view) = name.strip_prefix("view:") {
                    match self.view_index(view) {
                        Some(index) => self.switch(index),
                        None => self.message = Some(format!("no view named {view}")),
                    }
                }
            }
        }
    }

    /// Change view from the keyboard or a tab, closing what is on top.
    pub fn switch(&mut self, index: usize) {
        self.menu = None;
        self.picker = None;
        self.pager = None;
        self.show(index);
    }

    fn step(&mut self, step: isize) {
        if let Some(pager) = self.pager.as_mut() {
            let last = pager.lines.len().saturating_sub(1);
            pager.scroll = pager.scroll.saturating_add_signed(step).min(last);
        } else if let Some(menu) = self.menu.as_mut() {
            let last = menu.visible.len().saturating_sub(1);
            let current = menu.list.selected().unwrap_or(0);
            menu.list
                .select(Some(current.saturating_add_signed(step).min(last)));
        } else if let Some(picker) = self.picker.as_mut() {
            picker.step(step);
        } else if let Some(view) = self.views.get_mut(self.current) {
            if view.focus.is_none() {
                view.moved = true;
            }
            view.focused().step(step);
        }
    }

    fn cycle_pane(&mut self, step: isize) {
        let Some(view) = self.views.get_mut(self.current) else {
            return;
        };
        let mut panes = vec![0];
        panes.extend(
            (0..view.sections.len())
                .filter(|&i| view.sections[i].list.is_some())
                .map(|i| i + 1),
        );
        let current = view.section_index().map_or(0, |i| i + 1);
        let position = panes.iter().position(|&p| p == current).unwrap_or(0);
        let next = (position as isize + step).rem_euclid(panes.len() as isize);
        view.focus_pane(panes[next as usize]);
        self.editing_filter = false;
    }

    /// Undo the innermost thing: a filter, a pane, a view, then the program.
    fn back(&mut self) {
        if self.pager.is_some() {
            self.pager = None;
        } else if let Some(menu) = self.menu.as_mut() {
            if menu.filter.take().is_some() {
                menu.update(&self.fuzzy);
            } else if !menu.leave(&self.fuzzy) {
                self.menu = None;
            }
        } else if let Some(picker) = &self.picker {
            if picker.filter.is_empty() {
                self.picker = None;
            } else {
                self.clear_filter();
            }
        } else if self.editing_filter {
            self.editing_filter = false;
            self.clear_filter();
        } else if let Some(view) = self.view() {
            let filtered = match view.focused_section() {
                Some(section) => section.list.as_ref().is_some_and(|l| !l.filter.is_empty()),
                None => !view.list.filter.is_empty(),
            };
            if filtered {
                self.clear_filter();
            } else if view.focus.is_some() {
                self.views[self.current].focus = None;
            } else if self.current != 0 {
                self.switch(0);
            } else {
                self.quit = true;
            }
        } else {
            self.quit = true;
        }
    }

    /// Go into what is selected: the view decides, else the detail, else `cd`.
    fn open(&mut self) {
        let Some(view) = self.view() else {
            return;
        };
        if view.focus.is_some() {
            return self.open_menu();
        }
        let name = view.name.clone();
        let Some(item) = view.list.selected().map(|r| r.item.clone()) else {
            return;
        };
        if let Some((_, open)) = self.function(&name, "open") {
            let handled = self
                .call(&open, Some(&item), item.clone())
                .is_none_or(|v| matches!(v.into_iter().next(), Some(Value::Boolean(true))));
            if handled {
                return;
            }
        }
        if self
            .view()
            .is_some_and(|v| v.sections.iter().any(|s| s.list.is_some()))
        {
            self.cycle_pane(1);
        } else {
            self.choose();
        }
    }

    fn reload(&mut self) {
        let Some(view) = self.views.get_mut(self.current) else {
            return;
        };
        view.stale = true;
        let name = view.name.clone();
        let item = view.list.selected().map(|r| r.item.clone());
        if !self.hook(&name, "reload", item) {
            self.hook(&name, "load", None);
        }
    }

    fn choose(&mut self) {
        let Some(dir) = self.context().and_then(|(c, _)| field(&c, "dir")) else {
            return;
        };
        if Path::new(&dir).is_dir() {
            self.chosen = Some(dir.into());
            self.quit = true;
        } else {
            self.message = Some(format!("{} doesn't exist yet", self.tilde(&dir)));
        }
    }

    fn tilde(&self, path: &str) -> String {
        match self
            .home
            .as_deref()
            .and_then(|h| Path::new(path).strip_prefix(h).ok())
        {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => format!("~/{}", rest.display()),
            None => path.to_string(),
        }
    }

    // ---- actions ----------------------------------------------------------------

    /// What the focused list has selected, as scripts see it. In a section that
    /// is the row's item on top of the list item, which is returned too.
    pub fn context(&self) -> Option<(Table, Option<Table>)> {
        if let Some(picker) = &self.picker {
            let line = picker.line(*picker.matches.get(picker.selected)?);
            let item = self.script.call(&picker.pick.item, None, line);
            return match item.map(|v| v.into_iter().next()) {
                Ok(Some(Value::Table(item))) => Some((item, None)),
                Ok(_) => None,
                Err(e) => {
                    self.script.report(&e);
                    None
                }
            };
        }
        let view = self.view()?;
        let parent = view.list.selected()?.item.clone();
        let child = view
            .focused_section()
            .and_then(|s| s.list.as_ref()?.selected())
            .map(|r| r.item.clone());
        let Some(child) = child else {
            return Some((parent, None));
        };
        let merged = self.script.new_table().ok()?;
        for table in [&parent, &child] {
            for (key, value) in table.pairs::<Value, Value>().flatten() {
                merged.set(key, value).ok()?;
            }
        }
        Some((merged, Some(parent)))
    }

    /// The entries and the context they are for. A selection without entries of
    /// its own, such as a changed file, gets the list item's.
    fn entries(&mut self) -> Option<(Vec<Rc<Action>>, Table)> {
        let (context, parent) = self.context()?;
        let kind = |c: &Table| field(c, "kind").unwrap_or_default();
        let actions = self.script.menu(&kind(&context), &context);
        match parent {
            Some(parent) if actions.is_empty() => {
                Some((self.script.menu(&kind(&parent), &parent), parent))
            }
            _ => Some((actions, context)),
        }
    }

    fn open_menu(&mut self) {
        let Some((actions, context)) = self.entries() else {
            return;
        };
        self.editing_filter = false;
        if actions.is_empty() {
            self.message = Some("no actions here".into());
            return;
        }
        let text = |name| field(&context, name).unwrap_or_default();
        let dir = self.tilde(&text("dir"));
        let title = match text("kind").as_str() {
            "branch" => format!("branch {}", text("branch")),
            "file" => format!("file {}", text("file")),
            "pr" => format!("{} #{}", text("repo"), text("number")),
            "repo" => format!("{} → {dir}", text("repo")),
            _ => dir,
        };
        let mut menu = Menu {
            title: printable(&title),
            root: actions,
            path: Vec::new(),
            filter: None,
            visible: Vec::new(),
            list: ListState::default(),
            context,
        };
        menu.update(&self.fuzzy);
        self.menu = Some(menu);
    }

    /// Run the entry at these keys for the selection, without showing the menu.
    /// If they lead to a group, the menu opens there.
    fn run_entry(&mut self, keys: &str) {
        self.menu = None;
        self.open_menu();
        for key in keys.chars() {
            if !self.choose_key(key) {
                self.menu = None;
                self.message = Some(format!("no entry '{keys}' here"));
                return;
            }
        }
    }

    fn filter_menu(&mut self) {
        if let Some(menu) = self.menu.as_mut() {
            menu.update(&self.fuzzy);
        }
    }

    /// Choose the entry with this key, if the menu shows one.
    fn choose_key(&mut self, key: char) -> bool {
        let found = self
            .menu
            .as_ref()
            .and_then(|m| m.visible.iter().position(|e| e.action.key == Some(key)));
        if let Some(index) = found {
            self.choose_entry(index);
        }
        found.is_some()
    }

    fn run_selected(&mut self) {
        if let Some(index) = self.menu.as_ref().and_then(|m| m.list.selected()) {
            self.choose_entry(index);
        }
    }

    /// Go into a group, or run an action and close the menu.
    fn choose_entry(&mut self, index: usize) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let Some(action) = menu.visible.get(index).map(|e| e.action.clone()) else {
            return;
        };
        if action.children().is_some() {
            menu.enter(action, &self.fuzzy);
        } else {
            let invocation = menu.invocation(index);
            self.menu = None;
            let Some(Invocation { action, context }) = invocation else {
                return;
            };
            match action.inline().cloned() {
                Some(function) => {
                    self.call(&function, Some(&context), context.clone());
                }
                None => self.pending = Some(Invocation { action, context }),
            }
        }
    }

    // ---- the outside ------------------------------------------------------------

    fn show_flash(&mut self, text: &str) {
        let text = printable(&text.replace(['\r', '\n'], " "));
        self.flash = Some((text, Instant::now() + Duration::from_secs(2)));
    }

    pub fn flash(&self) -> Option<&str> {
        self.flash.as_ref().map(|(text, _)| text.as_str())
    }

    /// Collect finished background programs and expire transient feedback.
    pub fn poll(&mut self) -> bool {
        let any = self.script.poll();
        if any {
            self.settle();
        }
        if self
            .flash
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() >= *until)
        {
            self.flash = None;
            return true;
        }
        any
    }

    /// Remember that a directory was used, for ranking.
    pub fn visit(&mut self, dir: &Path) {
        if dir.is_dir()
            && let Err(e) = self.db.visit(dir, zoxide::now())
        {
            self.message = Some(e.to_string());
        }
    }

    /// After an action that had the terminal.
    pub fn finished(&mut self, invocation: &Invocation, outcome: Outcome) {
        if outcome.ok
            && let Some(dir) = field(&invocation.context, "dir")
        {
            self.visit(Path::new(&dir));
        }
        self.settle();
        if self.quit {
            return;
        }
        if !outcome.ok {
            self.message = Some(format!("{} failed", invocation.action.label));
        }
        // It may have cloned something or changed the selected repository.
        if let Some(view) = self.views.get_mut(self.current) {
            view.stale = true;
            let name = view.name.clone();
            self.hook(&name, "after", Some(invocation.context.clone()));
        }
        self.settle();
    }
}

fn copy_to_clipboard(text: &str) -> bool {
    let tools: [&[&str]; 4] = [
        &["pbcopy"],
        &["wl-copy"],
        &["xclip", "-selection", "clipboard"],
        &["clip.exe"],
    ];
    tools.iter().any(|argv| {
        let child = Command::new(argv[0])
            .args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else {
            return false;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(text.as_bytes()).is_ok());
        child.wait().is_ok_and(|s| s.success()) && written
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Host;

    /// An app whose views are the test's own.
    fn app(code: &str) -> App {
        let db = Rc::new(Db::in_memory().unwrap());
        let script = Script::new(Host {
            store: db.clone(),
            dirs: Vec::new(),
        })
        .unwrap();
        script.exec(code, "test").unwrap();
        let mut app = App::new(script, db);
        let first = app.views.len() - 1;
        let name = app.views[first].name.clone();
        app.start(Some(&name), String::new());
        app
    }

    const FRUIT: &str = r#"
        ppm.view("fruit", {
          load = function(view)
            view:set({ { id = "apple" }, { id = "banana" }, { id = "cherry" } })
          end,
          row = function(item) return { item.id } end,
          detail = function(item)
            return {
              { title = "about", lines = { "a " .. item.id } },
              { id = "parts", title = "parts", rows = {
                { id = "skin", cells = { "skin" }, item = { kind = "part", part = "skin" } },
                { id = "core", cells = { "core" }, item = { kind = "part", part = "core" } },
              } },
            }
          end,
        })
        ppm.bind("fruit.parts", "x", function(ctx) ppm.message(ctx.id .. " " .. ctx.part) end)
    "#;

    fn selected(app: &App) -> &str {
        &app.view().unwrap().list.selected().unwrap().id
    }

    #[test]
    fn typing_a_directory_name_focuses_the_exact_match() {
        let mut app = app(r#"
            ppm.view("test_dirs", {
              load = function(view)
                view:set({ { id = "~/r/ta-ate-old" }, { id = "~/r/ta-ate" },
                           { id = "~/r/ta-ate-next" } })
              end,
              row = function(item) return { item.id } end,
              filter = function(item) return item.id end,
            })
        "#);
        for key in ["t", "a", "-", "a", "t", "e"] {
            app.input(key);
        }
        assert_eq!(selected(&app), "~/r/ta-ate");
        assert_eq!(app.view().unwrap().list.matches, [1, 0, 2]);
    }

    #[test]
    fn typing_filters_and_selection_drives_the_detail() {
        let mut app = app(FRUIT);
        assert_eq!(selected(&app), "apple");
        for key in ["a", "n"] {
            app.input(key);
        }
        assert_eq!(selected(&app), "banana");
        assert_eq!(app.view().unwrap().detail_for.as_deref(), Some("banana"));
        // esc clears the filter before it does anything else.
        app.input("esc");
        assert_eq!(app.view().unwrap().list.matches.len(), 3);
        assert!(!app.quit);
    }

    #[test]
    fn sections_have_their_own_keys_and_context() {
        let mut app = app(FRUIT);
        app.input("down");
        app.input("tab");
        assert_eq!(app.modes()[0], "fruit.parts");
        app.input("down");
        app.input("x");
        assert_eq!(app.message.as_deref(), Some("banana core"));
        app.input("/");
        app.input("s");
        let parts = app.view().unwrap().focused_section().unwrap();
        assert_eq!(parts.list.as_ref().unwrap().matches.len(), 1);
        app.input("esc");
        app.input("esc");
        assert_eq!(app.modes()[0], "fruit");
    }

    #[test]
    fn space_asks_for_actions_instead_of_filtering() {
        let mut app = app(FRUIT);
        app.script
            .exec(
                r#"ppm.action({ on = "fruit", key = "e", label = "eat", run = "true" })
                ppm.views.fruit.items[1].kind = "fruit"
                ppm.views.fruit:set(ppm.views.fruit.items)"#,
                "t",
            )
            .unwrap();
        app.settle();
        app.input("space");
        assert!(app.menu.is_some());
        assert_eq!(app.view().unwrap().list.filter, "");
    }

    #[test]
    fn menu_groups_open_close_and_search() {
        let mut app = app(FRUIT);
        app.script
            .exec(
                r#"ppm.action({ on = "fruit", key = "w", label = "wash", run = "true" })
                ppm.action({ on = "fruit", key = "c", label = "cut", actions = {
                  { key = "h", label = "in half", run = "true" },
                  { key = "s", label = "slices", run = "true" },
                } })
                ppm.bind("fruit", "ctrl-s", "entry:cs")
                ppm.bind("fruit", "ctrl-k", "entry:c")
                ppm.views.fruit.items[1].kind = "fruit"
                ppm.views.fruit:set(ppm.views.fruit.items)"#,
                "t",
            )
            .unwrap();
        app.settle();
        let shown = |app: &App| -> Vec<String> {
            let menu = app.menu.as_ref().unwrap();
            menu.visible.iter().map(|e| e.label.clone()).collect()
        };
        let ran = |app: &mut App| app.pending.take().map(|i| i.action.label.clone());

        app.input("space");
        assert_eq!(shown(&app), ["wash", "cut"]);
        app.input("c");
        assert_eq!(shown(&app), ["in half", "slices"]);
        // esc goes up a level, then closes; the group stays selected.
        app.input("esc");
        assert_eq!(app.menu.as_ref().unwrap().list.selected(), Some(1));
        app.input("right");
        app.input("left");
        app.input("esc");
        assert!(app.menu.is_none());

        // Filtering finds entries inside groups.
        app.input("space");
        for key in ["/", "s", "l", "i"] {
            app.input(key);
        }
        assert_eq!(shown(&app), ["cut › slices"]);
        app.input("enter");
        assert_eq!(ran(&mut app).as_deref(), Some("cut › slices"));
        assert!(app.menu.is_none());

        // Right arrow never runs anything.
        app.input("space");
        app.input("right");
        assert!(app.menu.is_some());
        assert_eq!(ran(&mut app), None);
        app.input("esc");

        app.input("ctrl-s");
        assert_eq!(ran(&mut app).as_deref(), Some("cut › slices"));
        app.input("ctrl-k");
        assert_eq!(shown(&app), ["in half", "slices"]);
    }

    #[test]
    fn new_items_keep_a_chosen_selection() {
        let mut app = app(FRUIT);
        app.input("down");
        app.script
            .exec(
                r#"ppm.views.fruit:set({ { id = "apricot" }, { id = "banana" } })"#,
                "t",
            )
            .unwrap();
        app.settle();
        assert_eq!(selected(&app), "banana");
        app.script
            .exec(r#"ppm.select("fruit", "apricot")"#, "t")
            .unwrap();
        app.settle();
        assert_eq!(selected(&app), "apricot");
    }

    #[test]
    fn broken_views_say_so_and_stay_usable() {
        let mut app = app(r#"
            ppm.view("broken", {
              load = function(view) view:set({ { id = "one" } }) end,
              row = function() error("bad row") end,
              detail = function() return { { lines = { 1 }, rows = 2 } } end,
            })
        "#);
        assert!(app.message.is_some());
        assert_eq!(selected(&app), "one");
        app.input("ctrl-c");
        assert!(app.quit);
    }

    fn wait(app: &mut App) {
        while app.script.busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
    }

    fn row_texts(app: &App, section: usize) -> Vec<String> {
        let list = app.view().unwrap().sections[section].list.as_ref().unwrap();
        list.rows.iter().map(|r| view::text(&r.cells)).collect()
    }

    #[test]
    fn built_in_dirs_view_shows_pins_and_switches_git_branches() {
        let root = std::env::temp_dir().join(format!("ppm-dirs-{}", std::process::id()));
        let (repo, plain) = (root.join("repo"), root.join("plain"));
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a file"), "one\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "first"]);
        git(&repo, &["branch", "other"]);
        git(&repo, &["mv", "a file", "new name"]);
        std::fs::write(repo.join("untracked"), "").unwrap();

        let db = Rc::new(Db::in_memory().unwrap());
        let dirs = [&repo, &plain].map(|path| zoxide::Dir {
            path: path.clone(),
            rank: 1.0,
            last_accessed: 0,
        });
        let script = Script::new(Host {
            store: db.clone(),
            dirs: dirs.into(),
        })
        .unwrap();
        // Don't pick up whatever happens to be cloned on this machine.
        let setup = format!(
            "ppm.setup({{ repos_root = '{}/none' }})",
            view::slashed(&root)
        );
        script.exec(&setup, "test").unwrap();
        let mut app = App::new(script, db.clone());
        app.start(None, String::new());
        wait(&mut app);

        assert_eq!(app.message, None);
        assert_eq!(row_texts(&app, 1).len(), 2);
        let changes = row_texts(&app, 2);
        assert_eq!(changes, ["R  a file → new name", "?? untracked"]);
        let row = view::text(&app.view().unwrap().list.rows[0].cells);
        assert!(row.ends_with("repo main ●2"), "{row}");

        // Switch to the other branch from its section.
        app.input("tab");
        let branches = row_texts(&app, 1);
        let other = branches.iter().position(|b| b.contains("other")).unwrap();
        app.input("home");
        app.views[0].sections[1]
            .list
            .as_mut()
            .unwrap()
            .state
            .select(Some(other));
        app.input("s");
        wait(&mut app);
        assert_eq!(app.message.as_deref(), Some("switched to other"));
        assert!(row_texts(&app, 1).iter().any(|b| b.starts_with("* other")));

        // Pinning moves a directory to the top, and its number opens the menu.
        app.input("esc");
        app.input("down");
        app.input("ctrl-t");
        assert_eq!(db.pins().unwrap(), std::slice::from_ref(&plain));
        assert_eq!(Path::new(selected(&app)), plain);
        app.input("up");
        app.input("1");
        assert!(app.menu.as_ref().unwrap().title().ends_with("plain"));
        app.input("esc");
        // Once something is typed, digits filter.
        app.input("p");
        app.input("1");
        assert!(app.menu.is_none());
        assert_eq!(app.view().unwrap().list.filter, "p1");

        // Enter on a directory opens its files rather than moving to the branches.
        app.input("esc");
        app.input("enter");
        wait(&mut app);
        assert!(app.picker.is_some());
        assert!(app.view().unwrap().focus.is_none());
        app.input("esc");

        // Find a file below the selected directory and view it.
        app.input("down");
        let repo_row = app.view().unwrap().list.rows.iter();
        let position = repo_row
            .map(|r| r.id.as_str())
            .position(|id| Path::new(id) == repo);
        app.views[0].list.state.select(position);
        std::fs::create_dir_all(repo.join("deep/er")).unwrap();
        std::fs::write(repo.join("deep/er/needle.rs"), "").unwrap();
        for dir in [&repo, &plain] {
            std::fs::write(dir.join("here"), "").unwrap();
        }
        app.input("ctrl-f");
        wait(&mut app);
        for key in ["n", "d", "l"] {
            app.input(key);
        }
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.line(picker.matches[0]), "deep/er/needle.rs");
        app.input("enter");
        let view = app.pending.take().unwrap();
        assert_eq!(view.action.label, "view with bat");
        assert_eq!(field(&view.context, "file").unwrap(), "deep/er/needle.rs");
        assert_eq!(Path::new(&field(&view.context, "cwd").unwrap()), repo);
        app.input("esc");
        app.input("esc");
        assert!(app.picker.is_none());

        // Outside git the tree is walked; the menu entry does the same as the key.
        let position = app.view().unwrap().list.rows.iter();
        let position = position
            .map(|r| r.id.as_str())
            .position(|id| Path::new(id) == plain);
        app.views[0].list.state.select(position);
        app.input("space");
        app.input("s");
        assert!(app.pending.is_none());
        wait(&mut app);
        let picker = app.picker.as_ref().unwrap();
        assert_eq!((picker.total(), picker.line(0)), (1, "here"));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn github_remotes_are_recognised() {
        let app = app(FRUIT);
        app.script
            .exec(
                r#"
                local slug = ppm.lib.slug_from_url
                for _, url in {
                  "https://github.com/Acme/Tool.git", "git@github.com:acme/tool.git\n",
                  "ssh://git@github.com/acme/tool", "git@github-work:acme/tool",
                  "https://token@github.com/acme/tool/",
                } do
                  assert(slug(url) == "acme/tool", url)
                end
                assert(slug("https://gitlab.com/acme/tool") == nil)
                assert(slug("/local/path") == nil)
                ppm.setup({ repos_root = "/r", projects = { web = { "web-" } } })
                assert(ppm.lib.expected_path("web-app") == "/r/web/web-app")
                assert(ppm.lib.expected_path("tool") == "/r/tool")
                "#,
                "test",
            )
            .unwrap();
    }

    /// Every commented example in the starter `init.luau` is real code.
    #[test]
    fn template_examples_run() {
        let mut code = String::new();
        let mut example = false;
        for line in crate::script::TEMPLATE.lines() {
            let line = line.strip_prefix("-- ").unwrap_or(line);
            example |= line.starts_with("ppm.") || line.starts_with("local ");
            if line.is_empty() {
                example = false;
            }
            if example && !line.contains("require(") {
                code.push_str(line);
                code.push('\n');
            }
        }
        let mut app = app(&code);
        app.switch(app.view_index("worktrees").unwrap());
        app.settle();
        wait(&mut app);
        app.switch(app.view_index("dirs").unwrap());
        app.settle();
        // The worktrees example reads a repository that needn't exist here.
        assert!(app.message.is_none(), "{:?}\n{code}", app.message);
    }
}
