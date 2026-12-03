//! What views hand to the core to draw, read from Luau tables.
//!
//! Rows are converted once, when set or refreshed, so drawing never calls Lua.

use mlua::{Table, Value};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub fg: Option<String>,
    pub bold: bool,
    pub dim: bool,
    /// Highlight the characters matched by the filter.
    pub matched: bool,
    /// Cut from the left when the row doesn't fit.
    pub shorten: bool,
}

pub type Cell = Vec<Span>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    Percent(u16),
    Length(u16),
    Fill,
}

#[derive(Debug, Clone)]
pub struct Row {
    /// Keeps the selection in place when rows are replaced.
    pub id: String,
    pub cells: Vec<Cell>,
    /// What the filter matches.
    pub filter: String,
    /// The Lua table the row stands for.
    pub item: Table,
}

pub struct Section {
    pub id: String,
    pub title: String,
    pub content: Content,
}

pub enum Content {
    Text(Vec<Cell>),
    /// A selectable list.
    List {
        rows: Vec<Row>,
        columns: Vec<Width>,
    },
}

fn fail(message: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(message.into())
}

/// A path as scripts see it: with forward slashes, which Windows accepts too.
pub fn slashed(path: &std::path::Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.into_owned()
    }
}

/// Control characters from file names and the like must not reach the terminal.
pub fn printable(text: &str) -> String {
    text.replace('\t', "    ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn span(value: &Value) -> mlua::Result<Span> {
    let plain = |text: String| Span {
        text: printable(&text),
        ..Span::default()
    };
    Ok(match value {
        Value::String(s) => plain(s.to_string_lossy()),
        Value::Integer(n) => plain(n.to_string()),
        Value::Number(n) => plain(n.to_string()),
        Value::Table(t) => {
            let flag = |name| t.get::<Option<bool>>(name).map(Option::unwrap_or_default);
            let text: mlua::LuaString = t.get("text")?;
            Span {
                text: printable(&text.to_string_lossy()),
                fg: t.get("fg")?,
                bold: flag("bold")?,
                dim: flag("dim")?,
                matched: flag("match")?,
                shorten: flag("shorten")?,
            }
        }
        other => return Err(fail(format!("a cell can't be a {}", other.type_name()))),
    })
}

/// A cell of plain text.
pub fn cell_of(text: &str) -> Cell {
    vec![Span {
        text: printable(text),
        ..Span::default()
    }]
}

/// A string, a span table (it has `text`), or a list of those.
pub fn cell(value: &Value) -> mlua::Result<Cell> {
    match value {
        Value::Table(t) if !t.contains_key("text")? => {
            t.sequence_values::<Value>().map(|v| span(&v?)).collect()
        }
        Value::Nil => Ok(Vec::new()),
        other => Ok(vec![span(other)?]),
    }
}

pub fn cells(table: &Table) -> mlua::Result<Vec<Cell>> {
    table
        .sequence_values::<Value>()
        .map(|v| cell(&v?))
        .collect()
}

pub fn columns(spec: Option<Table>) -> mlua::Result<Vec<Width>> {
    let Some(spec) = spec else {
        return Ok(Vec::new());
    };
    spec.sequence_values::<Value>()
        .map(|value| match value? {
            Value::Integer(n) => Ok(Width::Length(n.try_into().unwrap_or(0))),
            Value::Number(n) => Ok(Width::Length(n as u16)),
            Value::String(s) => {
                let s = s.to_str()?;
                if &*s == "fill" {
                    return Ok(Width::Fill);
                }
                s.strip_suffix('%')
                    .and_then(|n| n.parse().ok())
                    .map(Width::Percent)
                    .ok_or_else(|| fail(format!("bad column width \"{}\"", &*s)))
            }
            _ => Err(fail("a column width is a number, \"fill\" or \"40%\"")),
        })
        .collect()
}

fn rows(list: &Table) -> mlua::Result<Vec<Row>> {
    list.sequence_values::<Table>()
        .enumerate()
        .map(|(i, row)| {
            let row = row?;
            let cells = cells(&row.get::<Table>("cells")?)?;
            let id: Option<String> = row.get("id")?;
            let filter: Option<String> = row.get("filter")?;
            Ok(Row {
                id: id.unwrap_or_else(|| i.to_string()),
                filter: filter.map_or_else(|| text(&cells), |f| printable(&f)),
                item: row.get("item")?,
                cells,
            })
        })
        .collect()
}

/// What a view's `detail` returns.
pub fn sections(list: &Table) -> mlua::Result<Vec<Section>> {
    list.sequence_values::<Table>()
        .map(|section| {
            let section = section?;
            let title: String = section.get::<Option<String>>("title")?.unwrap_or_default();
            let id: Option<String> = section.get("id")?;
            let content = match section.get::<Option<Table>>("rows")? {
                Some(list) => Content::List {
                    rows: rows(&list)?,
                    columns: columns(section.get("columns")?)?,
                },
                None => Content::Text(match section.get::<Option<Table>>("lines")? {
                    Some(lines) => cells(&lines)?,
                    None => Vec::new(),
                }),
            };
            Ok(Section {
                id: id.unwrap_or_else(|| title.clone()),
                title: printable(&title),
                content,
            })
        })
        .collect()
}

/// The plain text of a row, for filtering when the view doesn't say.
pub fn text(cells: &[Cell]) -> String {
    cells
        .iter()
        .map(|cell| cell.iter().map(|s| s.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}
