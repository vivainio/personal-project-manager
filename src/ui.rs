//! Rendering: view tabs, the list, the detail sections and what floats above.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Clear, List, ListItem, Paragraph, Row, Table, Wrap};

use crate::app::{App, Listing, Menu, Pager, Picker};
use crate::fuzzy::{self, Fuzzy};
use crate::mouse::Areas;
use crate::view::{self, Cell, Content, Width, printable};

const SELECTED: Style = Style::new().add_modifier(Modifier::REVERSED);

pub fn draw(frame: &mut Frame, app: &mut App) {
    let [tabs, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    app.areas = Areas::default();
    draw_tabs(frame, tabs, app);
    if let Some(pager) = &app.pager {
        draw_pager(frame, body, pager);
    } else if let Some(picker) = app.picker.as_mut() {
        app.areas.picker = body;
        draw_picker(frame, body, picker, &app.fuzzy);
    } else {
        draw_view(frame, body, app);
    }

    if let Some(menu) = app.menu.as_mut() {
        app.areas.menu = draw_menu(frame, body, menu);
    }

    if let Some(text) = app.flash() {
        frame.render_widget(Line::from(text).yellow().bold(), footer);
        return;
    }

    // Buttons first, then the message or key hints in whatever room is left.
    let bindings = app.bindings();
    let mut rest = footer;
    for binding in &bindings {
        let Some(label) = &binding.button else {
            continue;
        };
        let label = format!(" {} ", printable(label));
        let width = (label.chars().count() as u16).min(rest.width);
        let button = Rect { width, ..rest };
        let text = Line::from(label).add_modifier(Modifier::REVERSED);
        frame.render_widget(text, button);
        app.areas.buttons.push((button, binding.key.clone()));
        let used = (width + 1).min(rest.width);
        rest.x += used;
        rest.width -= used;
    }

    let line = match &app.message {
        Some(message) => Line::from(message.as_str()).yellow(),
        None => {
            let hints: Vec<&str> = bindings.iter().filter_map(|b| b.help.as_deref()).collect();
            Line::from(printable(&hints.join("  "))).dim()
        }
    };
    frame.render_widget(line, rest);
}

fn draw_tabs(frame: &mut Frame, area: Rect, app: &mut App) {
    let mut rest = area;
    for (i, view) in app.views.iter().enumerate() {
        let label = format!(" {} ", view.title);
        let width = (label.chars().count() as u16).min(rest.width);
        let tab = Rect { width, ..rest };
        let style = if i == app.current {
            Style::new()
                .fg(Color::Cyan)
                .add_modifier(Modifier::REVERSED)
        } else {
            Style::new().add_modifier(Modifier::DIM)
        };
        frame.render_widget(Line::styled(label, style), tab);
        app.areas.tabs.push((tab, i));
        let used = (width + 1).min(rest.width);
        rest.x += used;
        rest.width -= used;
    }
}

fn pane(title: String, focused: bool) -> Block<'static> {
    let style = if focused {
        Style::new().fg(Color::Cyan)
    } else {
        Style::new().fg(Color::DarkGray)
    };
    Block::bordered().border_style(style).title(title)
}

fn color(name: &str) -> Option<Color> {
    name.parse().ok()
}

/// Drop leading characters so the most specific part of a path stays visible.
/// `hits` are char positions to highlight, and move along with the text.
fn shorten(path: &str, hits: &[usize], width: usize) -> (String, Vec<usize>) {
    let len = path.chars().count();
    if len <= width {
        return (path.to_string(), hits.to_vec());
    }
    let skip = len + 1 - width.max(1);
    let tail: String = path.chars().skip(skip).collect();
    let hits = hits.iter().filter(|&&i| i >= skip).map(|i| i - skip + 1);
    (format!("…{tail}"), hits.collect())
}

/// Split `text` into spans, emphasising the chars at the sorted positions `hits`.
fn highlight(text: &str, hits: &[usize], base: Style) -> Vec<Span<'static>> {
    let hit_style = base.fg(Color::Cyan).add_modifier(Modifier::BOLD);
    let mut runs: Vec<(String, bool)> = Vec::new();
    for (i, c) in text.chars().enumerate() {
        let hit = hits.binary_search(&i).is_ok();
        match runs.last_mut() {
            Some((run, was_hit)) if *was_hit == hit => run.push(c),
            _ => runs.push((c.to_string(), hit)),
        }
    }
    runs.into_iter()
        .map(|(run, hit)| Span::styled(run, if hit { hit_style } else { base }))
        .collect()
}

fn style(span: &view::Span) -> Style {
    let mut style = Style::new();
    if let Some(fg) = span.fg.as_deref().and_then(color) {
        style = style.fg(fg);
    }
    if span.bold {
        style = style.add_modifier(Modifier::BOLD);
    }
    if span.dim {
        style = style.add_modifier(Modifier::DIM);
    }
    style
}

/// A cell as a line, highlighting what `filter` matched. `width` is what
/// shortenable text has to fit in.
fn line(cell: &Cell, fuzzy: &Fuzzy, filter: &str, width: Option<usize>) -> Line<'static> {
    let pattern = fuzzy::pattern(filter);
    let fixed: usize = cell
        .iter()
        .filter(|s| !s.shorten)
        .map(|s| Span::raw(s.text.as_str()).width())
        .sum();
    let mut spans = Vec::new();
    for span in cell {
        let hits = if span.matched {
            fuzzy.find(&pattern, &span.text).unwrap_or_default()
        } else {
            Vec::new()
        };
        let (text, hits) = match width {
            // Even beside long markers, keep a readable stretch.
            Some(width) if span.shorten => {
                shorten(&span.text, &hits, width.saturating_sub(fixed).max(16))
            }
            _ => (span.text.clone(), hits),
        };
        spans.extend(highlight(&text, &hits, style(span)));
    }
    Line::from(spans)
}

fn table(listing: &Listing, columns: &[Width], area: Rect, fuzzy: &Fuzzy) -> Table<'static> {
    let count = listing
        .rows
        .iter()
        .map(|r| r.cells.len())
        .max()
        .unwrap_or(1)
        .max(1);
    let widths: Vec<Constraint> = (0..count)
        .map(|i| match columns.get(i) {
            Some(Width::Percent(n)) => Constraint::Percentage(*n),
            Some(Width::Length(n)) => Constraint::Length(*n),
            Some(Width::Fill) | None => Constraint::Fill(1),
        })
        .collect();
    // Shortening needs the width, which is only plain with a single column.
    let width = (count == 1).then(|| usize::from(area.width.saturating_sub(2)));
    let rows: Vec<Row> = listing
        .matches
        .iter()
        .map(|&i| {
            let cells = &listing.rows[i].cells;
            Row::new(
                cells
                    .iter()
                    .map(|cell| Text::from(line(cell, fuzzy, &listing.filter, width))),
            )
        })
        .collect();
    Table::new(rows, widths)
}

/// Rows a text section needs when wrapped to `width`.
fn height(lines: &[Cell], width: u16) -> u16 {
    let width = usize::from(width.max(1));
    let rows: usize = lines
        .iter()
        .map(|cell| {
            let len: usize = cell
                .iter()
                .map(|s| Span::raw(s.text.as_str()).width())
                .sum();
            len.div_ceil(width).max(1)
        })
        .sum();
    rows.try_into().unwrap_or(u16::MAX)
}

fn draw_view(frame: &mut Frame, area: Rect, app: &mut App) {
    let editing = app.editing_filter;
    let Some(view) = app.views.get_mut(app.current) else {
        return;
    };
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(view.split), Constraint::Fill(1)]).areas(area);

    let focus = view.focus.clone();
    let list = &mut view.list;
    let title = format!(
        " {}/{} > {} ",
        list.matches.len(),
        list.rows.len(),
        list.filter
    );
    // The view's columns are for the list; one cell per row needs none.
    let widget = table(list, &view.columns, left, &app.fuzzy)
        .block(pane(title, focus.is_none()))
        .row_highlight_style(SELECTED);
    app.areas.panes.push((left, 0));
    frame.render_stateful_widget(widget, left, &mut list.state);

    if view.sections.is_empty() {
        frame.render_widget(pane(String::new(), false), right);
        return;
    }
    let inner = right.width.saturating_sub(2);
    let last = view.sections.len() - 1;
    let constraints: Vec<Constraint> = view
        .sections
        .iter()
        .enumerate()
        .map(|(i, s)| match &s.section.content {
            Content::Text(lines) if i < last => {
                Constraint::Length((height(lines, inner) + 2).min((right.height / 2).max(3)))
            }
            _ => Constraint::Fill(1),
        })
        .collect();
    let areas = Layout::vertical(constraints).split(right);
    for (i, (section, &area)) in view.sections.iter_mut().zip(areas.iter()).enumerate() {
        let id = &section.section.id;
        let focused = focus.as_ref() == Some(id);
        match (&section.section.content, section.list.as_mut()) {
            (Content::List { columns, .. }, Some(list)) => {
                let title = if (focused && editing) || !list.filter.is_empty() {
                    format!(
                        " {} {}/{} / {} ",
                        section.section.title,
                        list.matches.len(),
                        list.rows.len(),
                        list.filter
                    )
                } else {
                    format!(" {} ", section.section.title)
                };
                let widget = table(list, columns, area, &app.fuzzy)
                    .block(pane(title, focused))
                    .row_highlight_style(if focused { SELECTED } else { Style::new() });
                app.areas.panes.push((area, i + 1));
                frame.render_stateful_widget(widget, area, &mut list.state);
            }
            (Content::Text(lines), _) => {
                let lines: Vec<Line> = lines
                    .iter()
                    .map(|cell| line(cell, &app.fuzzy, "", None))
                    .collect();
                let title = format!(" {} ", section.section.title);
                let text = Paragraph::new(lines)
                    .wrap(Wrap { trim: false })
                    .block(pane(title, false));
                frame.render_widget(text, area);
            }
            (Content::List { .. }, None) => {}
        }
    }
}

/// Only the rows on screen are built, so large trees stay quick.
fn draw_picker(frame: &mut Frame, area: Rect, picker: &mut Picker, fuzzy: &Fuzzy) {
    let height = usize::from(area.height.saturating_sub(2)).max(1);
    let lowest = picker.selected.saturating_sub(height - 1);
    picker.offset = picker.offset.clamp(lowest, picker.selected);
    let width = usize::from(area.width.saturating_sub(2));
    let pattern = fuzzy::pattern(&picker.filter);
    let items: Vec<ListItem> = picker
        .matches
        .iter()
        .enumerate()
        .skip(picker.offset)
        .take(height)
        .map(|(row, &i)| {
            let text = printable(picker.line(i));
            let hits = fuzzy.find(&pattern, &text).unwrap_or_default();
            let (text, hits) = shorten(&text, &hits, width);
            let item = ListItem::new(Line::from(highlight(&text, &hits, Style::new())));
            if row == picker.selected {
                item.style(SELECTED)
            } else {
                item
            }
        })
        .collect();
    let title = format!(
        " {} {}/{} > {} ",
        printable(picker.title()),
        picker.matches.len(),
        picker.total(),
        picker.filter
    );
    frame.render_widget(List::new(items).block(pane(title, true)), area);
}

fn draw_menu(frame: &mut Frame, area: Rect, menu: &mut Menu) -> Rect {
    let items: Vec<ListItem> = menu
        .visible
        .iter()
        .map(|entry| {
            let a = &entry.action;
            let key = Span::from(format!(" {}  ", a.key.unwrap_or(' ')))
                .cyan()
                .bold();
            let mut spans = vec![key, Span::from(printable(&entry.label))];
            if a.children().is_some() {
                spans.push(Span::from(" ▸").dim());
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let title = match &menu.filter {
        Some(filter) => format!(" {} / {filter} ", menu.title()),
        None => format!(" {} ", menu.title()),
    };
    // Sized for the whole level, so filtering doesn't make the box jump about.
    let widest = menu
        .level()
        .iter()
        .map(|a| a.label.chars().count() + 6)
        .chain(menu.visible.iter().map(|e| e.label.chars().count() + 4))
        .max()
        .unwrap_or(0);
    let width = (widest.max(title.chars().count()) + 4).min(area.width.into());
    let height = (menu.level().len().max(menu.visible.len()) + 2).min(area.height.into());
    let popup = area.centered(
        Constraint::Length(width as u16),
        Constraint::Length(height as u16),
    );
    let list = List::new(items)
        .block(pane(title, true))
        .highlight_style(SELECTED);
    frame.render_widget(Clear, popup);
    frame.render_stateful_widget(list, popup, &mut menu.list);
    popup
}

fn draw_pager(frame: &mut Frame, area: Rect, pager: &Pager) {
    let height = usize::from(area.height.saturating_sub(2));
    let lines: Vec<Line> = pager
        .lines
        .iter()
        .skip(pager.scroll)
        .take(height)
        .map(|l| {
            let line = Line::from(l.as_str());
            if !pager.diff {
                line
            } else if l.starts_with('+') {
                line.green()
            } else if l.starts_with('-') {
                line.red()
            } else if l.starts_with("@@") {
                line.cyan()
            } else {
                line
            }
        })
        .collect();
    let block = pane(format!(" {} ", pager.title), true);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}
