//! The tiled view of a project chat's threads: a responsive grid of live session panes.

use opencode_i18n::t;
use opencode_ui::palette::{Pal, kit};
use opencode_ui::scroller::scroller;
use opencode_ui::widgets::button;
use rune::{Direction, El, Tx, col, el, row, spacer, text};
use rune_kit::{ButtonVariant, ControlSize, IconButton, IconButtonVariant};
use rune_theme_opencode::icons as ic;

use super::view::{HEADING, LABEL, SMALL, dot, status_label};
use super::{Chat, Job, ProjectChatHost, State, Status, Thread};

/// The page header above the pane grid.
const HEAD_H: f32 = 40.0;

/// Which page a project chat's threads are shown as.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tiles {
    /// The thread list beside the chat or thread session.
    #[default]
    List,
    /// The grid is open for the project chat `chat`.
    Open { chat: String },
}

impl Tiles {
    pub fn is_open(&self) -> bool {
        matches!(self, Tiles::Open { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Toggle { chat: String },
    OpenChat { chat: String, session: String },
    Leave,
    OpenThread { session: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Effects {
    pub(super) redraw: bool,
    pub(super) open: Option<String>,
}

pub(super) fn step(tiles: &mut Tiles, event: Event) -> Effects {
    let mut effects = Effects { redraw: true, open: None };
    match event {
        Event::Toggle { chat } => {
            *tiles = match tiles {
                Tiles::Open { chat: open } if *open == chat => Tiles::List,
                _ => Tiles::Open { chat },
            };
        }
        Event::OpenChat { chat, session } => {
            *tiles = Tiles::Open { chat };
            effects.open = Some(session);
        }
        Event::Leave => *tiles = Tiles::List,
        Event::OpenThread { session } => {
            *tiles = Tiles::List;
            effects.open = Some(session);
        }
    }
    effects
}

pub(super) fn is_open_for(st: &State, chat: &str) -> bool {
    matches!(&st.tiles, Tiles::Open { chat: open } if open == chat)
}

/// The number of live pane columns that fit a panel `width` wide.
pub fn tile_columns(width: f32) -> usize {
    if !width.is_finite() || width <= 0.0 {
        2
    } else if width >= 1280.0 {
        3
    } else if width >= 760.0 {
        2
    } else {
        1
    }
}

/// The height of each pane row that divides a panel `panel_h` tall into `rows` equal rows,
/// quantized to 8 pt so resizing rarely rebuilds the grid.
pub fn tile_row_height(panel_h: f32, rows: usize) -> f32 {
    if !panel_h.is_finite() || panel_h <= 0.0 {
        return 288.0;
    }
    let raw = ((panel_h - HEAD_H).max(0.0) / rows.max(1) as f32).clamp(220.0, 900.0);
    (raw / 8.0).floor() * 8.0
}

/// The timeline measure each pane lays its rows out at.
fn pane_content_w(columns: usize) -> f32 {
    match columns {
        1 => 440.0,
        2 => 320.0,
        _ => 360.0,
    }
}

/// The button that opens (or closes) the tiled view beside the thread list.
pub(super) fn tiles_button<H: ProjectChatHost + 'static>(p: &Pal, chat: &Chat, current: Option<&str>) -> El {
    let key = format!("project-chat-tiles-{}", chat.id);
    let id = chat.id.clone();
    let chat_session = chat.session.clone();
    let open = current.is_some();
    IconButton::new(&super::TILES_ICON)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(t!("rune.projectChat.tiles"))
        .on_press(move |s: &mut H, tx: &mut Tx| match open {
            true => super::toggle_tiles(s, &id, tx),
            false => super::open_chat_tiles(s, &id, &chat_session, tx),
        })
        .build(&kit(p))
        .key(key)
        .help(t!("rune.projectChat.tiles"))
}

/// The project's chat threads as a responsive grid of live, read-only session panes.
pub fn tiles_page<H: ProjectChatHost + 'static>(
    s: &H,
    p: &Pal,
    chat: &Chat,
    session: &str,
    columns: usize,
    row_h: f32,
) -> El {
    let columns = columns.clamp(1, 3);
    let content_w = pane_content_w(columns);
    let k = &kit(p);
    let back = button(t!("rune.projectChat.tiles.back"), ButtonVariant::Ghost)
        .icon(&ic::ARROW_LEFT)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut H, tx: &mut Tx| super::leave_tiles(s, tx))
        .build(k)
        .key("project-chat-tiles-back");
    let subtitle = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .flex_wrap()
        .child(text(t!("rune.projectChat.threads")).font(SMALL).color(p.muted))
        .children(Status::ALL.into_iter().filter_map(|status| {
            let count = chat.count(status);
            (count > 0).then(|| {
                row()
                    .gap(4.0)
                    .center_y()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(dot(p, status)).a11y_hidden())
                    .child(text(format!("{}: {count}", status_label(status))).font(SMALL).color(p.muted))
            })
        }))
        .children({
            let archived = chat.archived().count();
            (archived > 0).then(|| {
                row()
                    .gap(4.0)
                    .center_y()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(p.icon_faint).a11y_hidden())
                    .child(
                        text(format!("{}: {archived}", t!("rune.projectChat.status.archived")))
                            .font(SMALL)
                            .color(p.muted),
                    )
            })
        });
    let header = row()
        .key("project-chat-tiles-header")
        .w_full()
        .min_h(HEAD_H)
        .px(12.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .child(back)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(chat.name.clone())
                        .role("heading")
                        .level(2)
                        .font(HEADING)
                        .color(p.text)
                        .dir(Direction::Auto)
                        .truncate(),
                )
                .child(subtitle),
        );
    let body = if chat.threads.is_empty() {
        col()
            .key("project-chat-tiles-empty")
            .w_full()
            .px(12.0)
            .py(10.0)
            .child(text(t!("rune.projectChat.threads.empty")).font(opencode_ui::style::UI).color(p.muted).wrap())
    } else {
        // Archived threads stay in the tiled space, marked and grouped after the active ones.
        let mut ordered: Vec<&Thread> = chat.threads.iter().rev().collect();
        ordered.sort_by_key(|thread| (thread.archived, status_rank(thread.status)));
        let mut grid = col().key("project-chat-tiles-grid").w_full().gap(0.0);
        for (row_index, chunk) in ordered.chunks(columns).enumerate() {
            let mut line = row().key(format!("project-chat-tiles-row-{row_index}")).w_full().gap(0.0);
            for thread in chunk {
                line = line.child(tile::<H>(s, p, chat, thread, session, content_w, row_h));
            }
            for _ in chunk.len()..columns {
                line = line.child(el().grow(1.0).shrink().min_w(0.0).a11y_hidden());
            }
            grid = grid.child(line);
        }
        col()
            .key("project-chat-tiles-content")
            .w_full()
            .child(grid)
    };
    col()
        .key("project-chat-tiles")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .child(header)
        .child(el().w_full().h(0.5).fill(p.border).a11y_hidden())
        .child(scroller("project-chat-tiles-scroll").build::<H>(p, col().w_full().grow(1.0).shrink().min_h(0.0), body))
}

fn status_rank(status: Status) -> u8 {
    Status::ALL.iter().position(|s| *s == status).unwrap_or(Status::ALL.len()) as u8
}

fn tile<H: ProjectChatHost + 'static>(
    s: &H,
    p: &Pal,
    chat: &Chat,
    thread: &Thread,
    session: &str,
    content_w: f32,
    row_h: f32,
) -> El {
    let selected = thread.session.as_deref() == Some(session);
    let status = if thread.archived {
        format!("{} · {}", t!("rune.projectChat.status.archived"), status_label(thread.status))
    } else {
        status_label(thread.status).to_owned()
    };
    let k = &kit(p);
    let mut actions = row().gap(2.0).center_y();
    if thread.archived {
        let (id, restore) = (chat.id.clone(), thread.id.clone());
        actions = actions.child(
            IconButton::new(&ic::OUTLINE_UNDO)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label(t!("rune.projectChat.unarchive"))
                .on_press(move |s: &mut H, _: &mut Tx| {
                    s.spawn_job(Job::Unarchive { id: id.clone(), thread: restore.clone() })
                })
                .build(k)
                .key(format!("project-chat-tile-unarchive-{}", thread.id))
                .help(t!("rune.projectChat.unarchive")),
        );
    }
    if thread.status.is_open() {
        let (id, stop) = (chat.id.clone(), thread.id.clone());
        actions = actions.child(
            IconButton::new(&ic::STOP)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label(t!("rune.projectChat.stop"))
                .on_press(move |s: &mut H, _: &mut Tx| s.spawn_job(Job::Stop { id: id.clone(), thread: stop.clone() }))
                .build(k)
                .key(format!("project-chat-tile-stop-{}", thread.id))
                .help(t!("rune.projectChat.stop")),
        );
    }
    if let Some(open) = thread.session.clone() {
        actions = actions.child(
            IconButton::new(&ic::OUTLINE_MAXIMIZE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label(t!("rune.projectChat.tiles.open"))
                .on_press(move |s: &mut H, tx: &mut Tx| super::open_thread(s, &open, tx))
                .build(k)
                .key(format!("project-chat-tile-open-{}", thread.id))
                .help(t!("rune.projectChat.tiles.open")),
        );
    }
    let head = col()
        .w_full()
        .px(10.0)
        .pt(6.0)
        .pb(6.0)
        .gap(2.0)
        .child(
            row()
                .w_full()
                .min_h(24.0)
                .gap(6.0)
                .center_y()
                .child(
                    el().size(8.0, 8.0).radius(4.0)
                        .fill(if thread.archived { p.icon_faint } else { dot(p, thread.status) })
                        .a11y_hidden(),
                )
                .child(text(status.clone()).font(LABEL).color(p.muted))
                .child(spacer())
                .child(actions),
        )
        .child(
            text(thread.title.clone())
                .font(HEADING)
                .color(p.text)
                .dir(Direction::Auto)
                .truncate(),
        );
    let pane = match thread.session.as_deref() {
        Some(id) => s.live_session_view(id, p, content_w).map_or_else(
            || placeholder(p, thread),
            |view| col().w_full().grow(1.0).shrink().min_h(0.0).clip_soft(0.0).child(view),
        ),
        None => placeholder(p, thread),
    };
    col()
        .key(format!("project-chat-tile-{}", thread.id))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(row_h)
        .min_h(0.0)
        .gap(0.0)
        .fill(if selected { p.layer1 } else { p.bg_base })
        .border_sides([0.0, 0.0, 0.5, 0.5], p.border_muted)
        .role("group")
        .label(format!("{}: {}", thread.title, status))
        .child(head)
        .child(el().w_full().h(0.5).fill(p.border_muted).a11y_hidden())
        .child(pane)
}

fn placeholder(p: &Pal, thread: &Thread) -> El {
    let summary = thread.summary.split_whitespace().collect::<Vec<_>>().join(" ");
    let loading = thread.session.is_some() && thread.status.is_open();
    let message = if summary.is_empty() {
        if loading { t!("rune.projectChat.tiles.loading").to_owned() } else { t!("rune.projectChat.tiles.noSummary").to_owned() }
    } else {
        summary
    };
    let color = if thread.status == Status::Failed { p.danger } else { p.muted };
    col()
        .key(format!("project-chat-tile-placeholder-{}", thread.id))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(10.0)
        .pt(8.0)
        .pb(10.0)
        .child(text(message).font(SMALL).color(color).dir(Direction::Auto).wrap().max_lines(5))
}
