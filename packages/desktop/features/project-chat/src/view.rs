//! The project's chat and threads, drawn inside the project's own pages.

use opencode_i18n::t;
use opencode_ui::focus::FocusExt as _;
use opencode_ui::palette::{Pal, kit};
use opencode_ui::scroller::scroller;
use opencode_ui::widgets::button;
use rune::{Color, Direction, El, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::{ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextArea};
use rune_theme_opencode::icons as ic;

use super::{Change, Chat, Edit, Job, Load, ProjectChatHost, Status, Thread, Write, send, show, submit};

pub use super::tiles::{tile_columns, tile_row_height, tiles_page};

pub(super) const HEADING: TextStyle = TextStyle::new(13.0, 530.0).lh(16.0).tracking(-0.04);
pub(super) const BODY: TextStyle = TextStyle::new(13.0, 440.0).lh(20.0).tracking(-0.04);
pub(super) const ROW: TextStyle = TextStyle::new(13.0, 440.0).lh(16.0).tracking(-0.04);
pub(super) const SMALL: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
pub(super) const LABEL: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0).tracking(-0.04);

/// The list's width beside a session, and the least room the two need together.
const BESIDE_W: f32 = 264.0;
pub const BESIDE_MIN_ROOM: f32 = 960.0;

/// The most threads that may work at once (`Limit` in `packages/schema/src/project-chat.ts`).
const MAX_LIMIT: u64 = 10;

/// The chat and the threads of the project `id` at `directory`, above its sessions on Home. Nothing
/// on a server without project chats.
pub fn home_section<H: ProjectChatHost + 'static>(s: &H, p: &Pal, id: &str, directory: &str) -> Option<El> {
    let st = s.project_chat();
    let chat = st.chat_of(id, directory);
    if chat.is_none() && st.load != Load::Loaded {
        return None;
    }
    let hint = match chat {
        Some(chat) if !chat.brief.is_empty() => chat.brief.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => t!("rune.projectChat.hint").to_owned(),
    };
    let threads = chat.filter(|chat| !chat.threads.is_empty()).map(|chat| {
        col().w_full().gap(4.0).child(threads_heading::<H>(p, chat, None)).child(threads(s, p, chat, None))
    });
    Some(
        col()
            .key("project-chat-home")
            .w_full()
            .px(4.0)
            .pt(4.0)
            .pb(20.0)
            .gap(12.0)
            .child(chat_row(p, directory, Some(hint), false, st.opening.is_some(), |s: &mut H, directory, tx| super::open_chat(s, directory, tx)))
            .children(threads),
    )
}

/// How many of the project's threads need the user or are working, for its row on Home.
pub fn badge(p: &Pal, chat: &Chat) -> Option<El> {
    let (count, status) = match (chat.count(Status::Waiting), chat.count(Status::Working)) {
        (0, 0) => return None,
        (0, working) => (working, Status::Working),
        (waiting, _) => (waiting, Status::Waiting),
    };
    Some(
        row()
            .key("project-chat-badge")
            .label(format!("{}: {count}", status_label(status)))
            .gap(5.0)
            .pr(4.0)
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(dot(p, status)))
            .child(text(opencode_i18n::integer(count as i64)).font(SMALL).color(p.muted)),
    )
}

/// `session`'s page with its project next to it: the chat, the threads, then the other sessions.
pub fn beside<H: ProjectChatHost + 'static>(s: &H, p: &Pal, chat: &Chat, session: &str, page: El) -> El {
    let directory = chat.directory.clone();
    let sessions = s.sessions(chat).into_iter().map(|item| {
        let id = item.id.clone();
        list_row(p, format!("project-chat-session-{}", item.id), &item.title, item.id == session)
            .child(text(item.title).font(ROW).color(p.text).dir(Direction::Auto).truncate().a11y_hidden())
            .on_press(move |s: &mut H, tx: &mut Tx| s.open_session(&id, tx))
    });
    let new = IconButton::new(&ic::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(t!("command.session.new"))
        .on_press(move |s: &mut H, tx: &mut Tx| s.new_session(&directory, tx))
        .build(&kit(p))
        .key("project-chat-new-session")
        .help(t!("command.session.new"));
    let content = col()
        .w_full()
        .px(8.0)
        .pb(16.0)
        .gap(16.0)
        .child(chat_row(p, &chat.directory, None, chat.session == session, false, |s: &mut H, directory, tx| super::open_chat(s, directory, tx)))
        .child(col().key("project-chat-threads").w_full().gap(4.0).child(threads_heading::<H>(p, chat, Some(session))).child(threads(s, p, chat, Some(session))))
        .child(
            col()
                .key("project-chat-sessions")
                .w_full()
                .child(group_heading(p, t!("rune.projectChat.sessions")).child(spacer()).child(new))
                .children(sessions),
        );
    let list = col()
        .key("project-chat-list")
        .w(BESIDE_W)
        .h_full()
        .min_h(0.0)
        .child(
            row()
                .w_full()
                .h(48.0)
                .pl(16.0)
                // The panel's own controls sit in this corner.
                .pr(48.0)
                .center_y()
                .child(text(chat.name.clone()).role("heading").level(2).font(HEADING).color(p.text).dir(Direction::Auto).truncate()),
        )
        .child(scroller("project-chat-list-scroll").build::<H>(p, col().w_full().grow(1.0).shrink().min_h(0.0), content));
    row()
        .key("project-chat-beside")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().key("project-chat-page").grow(1.0).shrink().min_w(0.0).h_full().child(page))
        .child(el().w(0.5).h_full().fill(p.border).a11y_hidden())
        .child(list)
}

/// The brief, the thread limit and removal, for the settings of the project `id` at `directory`.
pub fn settings_section<H: ProjectChatHost + 'static>(s: &H, p: &Pal, id: &str, directory: &str) -> Option<El> {
    let st = s.project_chat();
    let k = &kit(p);
    let Some(chat) = st.chat_of(id, directory) else {
        let directory = directory.to_owned();
        return (st.load == Load::Loaded).then(|| {
            section(p).child(setting(p, t!("rune.projectChat.chat"), t!("rune.projectChat.hint")).child(
                button(t!("rune.projectChat.open"), ButtonVariant::Neutral)
                    .control_size(ControlSize::Small)
                    .disabled(st.opening.is_some())
                    .on_press(move |s: &mut H, tx: &mut Tx| super::open_chat(s, &directory, tx))
                    .build(k)
                    .key("project-chat-start"),
            ))
        });
    };
    let sending = st.write == Write::Sending;
    let editing = matches!(&st.edit, Edit::Brief { id } if *id == chat.id);
    let removing = matches!(&st.edit, Edit::Remove { id } if *id == chat.id);
    let edit = |key: &str, label: &str, variant: ButtonVariant, to: Edit| {
        button(label, variant)
            .control_size(ControlSize::Small)
            .disabled(sending)
            .on_press(move |s: &mut H, tx: &mut Tx| show(s, to.clone(), tx))
            .build(k)
            .key(key.to_owned())
    };
    let brief = if editing {
        col()
            .w_full()
            .py(12.0)
            .gap(8.0)
            .child(text(t!("rune.projectChat.brief")).font(HEADING).color(p.text))
            .child(
                TextArea::new(&st.brief)
                    .label(t!("rune.projectChat.brief"))
                    .placeholder(t!("rune.projectChat.brief.placeholder"))
                    .width(None)
                    .auto_grow(4, 12)
                    .return_inserts_newline(true)
                    .disabled(sending)
                    .on_edit(|s: &mut H| &mut s.project_chat_mut().brief)
                    .build(k)
                    .key("project-chat-brief"),
            )
            .child(confirm::<H>(p, &st.write, t!("common.save"), ButtonVariant::Submit))
    } else {
        let line = if chat.brief.is_empty() { t!("rune.projectChat.brief.description") } else { &chat.brief };
        setting(p, t!("rune.projectChat.brief"), line).child(edit("project-chat-edit", t!("common.edit"), ButtonVariant::Neutral, Edit::Brief { id: chat.id.clone() }))
    };
    let step = |key: &str, label: &str, glyph: &'static rune::Icon, to: u64| {
        let id = chat.id.clone();
        IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(label)
            .disabled(sending || !(1..=MAX_LIMIT).contains(&to))
            .on_press(move |s: &mut H, tx: &mut Tx| send(s, Job::Update { id: id.clone(), change: Change::Limit(to) }, tx))
            .build(k)
            .key(key.to_owned())
    };
    let limit = setting(p, t!("rune.projectChat.limit"), t!("rune.projectChat.limit.description")).child(
        row()
            .gap(6.0)
            .center_y()
            .child(step("project-chat-limit-less", t!("rune.projectChat.limit.less"), &ic::MINUS, chat.limit.saturating_sub(1)))
            .child(text(opencode_i18n::integer(chat.limit as i64)).font(ROW).color(p.text))
            .child(step("project-chat-limit-more", t!("rune.projectChat.limit.more"), &ic::PLUS, chat.limit + 1)),
    );
    let remove = if removing {
        col()
            .w_full()
            .py(12.0)
            .gap(8.0)
            .child(text(t!("rune.projectChat.remove.confirm")).font(HEADING).color(p.text).wrap())
            .child(text(t!("rune.projectChat.remove.description")).font(BODY).color(p.muted).wrap())
            .child(confirm::<H>(p, &st.write, t!("common.delete"), ButtonVariant::Danger))
    } else {
        setting(p, t!("rune.projectChat.remove"), t!("rune.projectChat.remove.description"))
            .child(edit("project-chat-delete", t!("common.delete"), ButtonVariant::Danger, Edit::Remove { id: chat.id.clone() }))
    };
    let failed = match &st.write {
        Write::Failed(message) if !editing && !removing => Some(failure(p, message)),
        Write::Failed(_) | Write::Idle | Write::Sending => None,
    };
    Some(section(p).child(brief).child(rule(p)).child(limit).children(failed).child(rule(p)).child(remove))
}

/// A card as the project settings' own list is.
fn section(p: &Pal) -> El {
    col().key("project-chat-settings").w_full().px(20.0).radius(8.0).fill(p.layer1).box_shadow(Pal::ring_in(p.border_muted))
}

fn setting(p: &Pal, title: &str, description: &str) -> El {
    row().w_full().py(12.0).gap(16.0).center_y().child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(text(title.to_owned()).font(HEADING).color(p.text).wrap())
            .child(text(description.to_owned()).font(BODY).color(p.muted).dir(Direction::Auto).wrap_anywhere()),
    )
}

fn rule(p: &Pal) -> El {
    el().w_full().h(0.5).fill(p.border).a11y_hidden()
}

fn group_heading(p: &Pal, label: &str) -> El {
    row().w_full().h(28.0).px(8.0).center_y().child(text(label.to_owned()).role("heading").level(3).font(LABEL).color(p.muted))
}

fn threads_heading<H: ProjectChatHost + 'static>(p: &Pal, chat: &Chat, current: Option<&str>) -> El {
    row()
        .w_full()
        .h(28.0)
        .pl(8.0)
        .pr(4.0)
        .gap(4.0)
        .center_y()
        .child(text(t!("rune.projectChat.threads")).role("heading").level(3).font(LABEL).color(p.muted))
        .child(spacer())
        .child(super::tiles::tiles_button::<H>(p, chat, current))
}

fn chat_row<H: ProjectChatHost + 'static>(
    p: &Pal,
    directory: &str,
    hint: Option<String>,
    selected: bool,
    opening: bool,
    open: fn(&mut H, &str, &mut Tx),
) -> El {
    let directory = directory.to_owned();
    // Home's New session button sits at the end of this line there.
    let end = if hint.is_some() { 136.0 } else { 8.0 };
    let item = list_row(p, "project-chat-open", t!("rune.projectChat.chat"), selected)
        .pr(end)
        .child(icon(&super::ICON, 16.0).color(p.icon_muted).a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .a11y_hidden()
                .child(text(t!("rune.projectChat.chat")).font(ROW).color(p.text).truncate())
                .children(hint.map(|line| text(line).font(SMALL).color(p.faint).dir(Direction::Auto).truncate())),
        );
    if opening || selected { item } else { item.on_press(move |s: &mut H, tx: &mut Tx| open(s, &directory, tx)) }
}

fn list_row(p: &Pal, key: impl Into<String>, label: &str, selected: bool) -> El {
    let base = row()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .w_full()
        .min_h(32.0)
        .px(8.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .focus_inset(p)
        .hover(if selected { Color::TRANSPARENT } else { p.hover })
        .press(p.pressed);
    if selected { base.fill(p.pressed) } else { base }
}

/// The chat's threads by status, the ones that need the user first.
fn threads_group<H: ProjectChatHost + 'static>(p: &Pal, chat: &Chat, shown: &[&Thread], status: Status, session: Option<&str>) -> Option<El> {
    let rows: Vec<&Thread> = shown.iter().rev().copied().filter(|thread| thread.status == status).collect();
    if rows.is_empty() {
        return None;
    }
    let heading = row()
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .child(el().size(6.0, 6.0).radius(3.0).fill(dot(p, status)).a11y_hidden())
        .child(text(status_label(status)).role("heading").level(3).font(LABEL).color(p.muted))
        .child(text(opencode_i18n::integer(rows.len() as i64)).font(LABEL).color(p.faint));
    Some(
        col()
            .key(format!("project-chat-group-{status:?}"))
            .w_full()
            .child(heading)
            .children(rows.into_iter().map(|thread| thread_row::<H>(p, chat, thread, session))),
    )
}

/// Finished threads past the newest few stay folded until asked for.
const FINISHED: usize = 4;

fn threads<H: ProjectChatHost + 'static>(s: &H, p: &Pal, chat: &Chat, session: Option<&str>) -> El {
    let mut list = col().w_full().gap(8.0);
    if chat.threads.is_empty() {
        return list.child(text(t!("rune.projectChat.threads.empty")).font(SMALL).color(p.faint).px(8.0).wrap());
    }
    let active: Vec<&Thread> = chat.active().collect();
    let archived: Vec<&Thread> = chat.archived().collect();
    let finished = |thread: &&Thread| matches!(thread.status, Status::Done | Status::Stopped);
    let total = active.iter().filter(|thread| finished(thread)).count();
    let all = s.project_chat().all_threads;
    // The threads are oldest first. The open one always shows.
    let mut skip = if all { 0 } else { total.saturating_sub(FINISHED) };
    let shown: Vec<&Thread> = active
        .iter()
        .copied()
        .filter(|thread| {
            let hide = skip > 0 && finished(&thread);
            if hide {
                skip -= 1;
            }
            !hide || (session.is_some() && thread.session.as_deref() == session)
        })
        .collect();
    let more = (total > FINISHED).then(|| {
        let label = if all {
            t!("rune.projectChat.threads.fewer").to_owned()
        } else {
            t!("rune.projectChat.threads.all", count = active.len())
        };
        list_row(p, "project-chat-more", &label, false)
            .child(text(label.clone()).font(SMALL).color(p.muted).a11y_hidden())
            .on_press(|s: &mut H, tx: &mut Tx| {
                let st = s.project_chat_mut();
                st.all_threads = !st.all_threads;
                tx.instant();
            })
    });
    if active.is_empty() {
        list = list.child(text(t!("rune.projectChat.threads.emptyActive")).font(SMALL).color(p.faint).px(8.0).wrap());
    }
    list = list
        .children(Status::ALL.into_iter().filter_map(|status| threads_group::<H>(p, chat, &shown, status, session)))
        .children(more);
    if archived.is_empty() {
        return list;
    }
    let show_archived = s.project_chat().show_archived;
    let toggle_label = if show_archived {
        t!("rune.projectChat.threads.archived.hide").to_owned()
    } else {
        t!("rune.projectChat.threads.archived.show", count = archived.len())
    };
    list = list.child(
        list_row(p, "project-chat-archived-toggle", &toggle_label, false)
            .child(icon(&ic::ARCHIVE, 14.0).color(p.icon_faint).a11y_hidden())
            .child(text(toggle_label.clone()).font(SMALL).color(p.muted).a11y_hidden())
            .on_press(|s: &mut H, tx: &mut Tx| {
                let st = s.project_chat_mut();
                st.show_archived = !st.show_archived;
                tx.instant();
            }),
    );
    let current_archived =
        session.is_some_and(|current| archived.iter().any(|thread| thread.session.as_deref() == Some(current)));
    if show_archived || current_archived {
        let rows: Vec<&Thread> = if show_archived {
            archived.into_iter().rev().collect()
        } else {
            archived.into_iter().filter(|thread| thread.session.as_deref() == session).collect()
        };
        list = list.child(archived_group::<H>(p, chat, &rows, session));
    }
    list
}

/// Archived threads under one heading, newest first, each still openable and restorable.
fn archived_group<H: ProjectChatHost + 'static>(p: &Pal, chat: &Chat, rows: &[&Thread], session: Option<&str>) -> El {
    let heading = row()
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .child(icon(&ic::ARCHIVE, 12.0).color(p.icon_faint).a11y_hidden())
        .child(text(t!("rune.projectChat.threads.archived")).role("heading").level(3).font(LABEL).color(p.muted))
        .child(text(opencode_i18n::integer(rows.len() as i64)).font(LABEL).color(p.faint));
    col()
        .key("project-chat-group-archived")
        .w_full()
        .child(heading)
        .children(rows.iter().map(|thread| thread_row::<H>(p, chat, thread, session)))
}

fn thread_row<H: ProjectChatHost + 'static>(p: &Pal, chat: &Chat, thread: &Thread, session: Option<&str>) -> El {
    let selected = session.is_some() && thread.session.as_deref() == session;
    let mut copy = col().grow(1.0).shrink().min_w(0.0).gap(2.0).a11y_hidden().child(
        text(thread.title.clone()).font(ROW).color(p.text).dir(Direction::Auto).truncate(),
    );
    if !thread.summary.is_empty() {
        let line = thread.summary.split_whitespace().collect::<Vec<_>>().join(" ");
        copy = copy.child(text(line).font(SMALL).color(p.faint).dir(Direction::Auto).truncate());
    }
    let mut item = list_row(p, format!("project-chat-thread-{}", thread.id), &thread.title, selected).hover_group().child(copy);
    if thread.status.is_open() {
        let (id, stop) = (chat.id.clone(), thread.id.clone());
        item = item.child(
            IconButton::new(&ic::STOP)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label(t!("rune.projectChat.stop"))
                .on_press(move |s: &mut H, _: &mut Tx| s.spawn_job(Job::Stop { id: id.clone(), thread: stop.clone() }))
                .build(&kit(p))
                .key(format!("project-chat-stop-{}", thread.id))
                .help(t!("rune.projectChat.stop")),
        );
    }
    if thread.archived {
        let (id, restore) = (chat.id.clone(), thread.id.clone());
        item = item.child(
            IconButton::new(&ic::OUTLINE_UNDO)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label(t!("rune.projectChat.unarchive"))
                .on_press(move |s: &mut H, _: &mut Tx| {
                    s.spawn_job(Job::Unarchive { id: id.clone(), thread: restore.clone() })
                })
                .build(&kit(p))
                .key(format!("project-chat-unarchive-{}", thread.id))
                .help(t!("rune.projectChat.unarchive")),
        );
    }
    match thread.session.clone() {
        Some(session) => item.on_press(move |s: &mut H, tx: &mut Tx| s.open_session(&session, tx)),
        // A queued thread has nothing to open yet.
        None => item,
    }
}

pub(super) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Waiting => t!("rune.projectChat.status.waiting"),
        Status::Working => t!("rune.projectChat.status.working"),
        Status::Queued => t!("rune.projectChat.status.queued"),
        Status::Failed => t!("rune.projectChat.status.failed"),
        Status::Stopped => t!("rune.projectChat.status.stopped"),
        Status::Done => t!("rune.projectChat.status.done"),
    }
}

pub(super) fn dot(p: &Pal, status: Status) -> Color {
    match status {
        Status::Waiting => p.warning,
        Status::Working => p.info,
        Status::Failed => p.danger,
        Status::Done => p.success,
        Status::Queued | Status::Stopped => p.icon_faint,
    }
}

fn failure(p: &Pal, message: &str) -> El {
    text(message.to_owned()).role("alert").font(BODY).color(p.danger).w_full().wrap_anywhere()
}

fn confirm<H: ProjectChatHost + 'static>(p: &Pal, write: &Write, label: &str, variant: ButtonVariant) -> El {
    let k = &kit(p);
    let sending = *write == Write::Sending;
    let buttons = row()
        .gap(8.0)
        .center_y()
        .child(
            button(label, if sending { ButtonVariant::Loading } else { variant })
                .control_size(ControlSize::Small)
                .disabled(sending)
                .on_press(|s: &mut H, tx: &mut Tx| submit(s, tx))
                .build(k)
                .key("project-chat-confirm"),
        )
        .child(
            button(t!("common.cancel"), ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(sending)
                .on_press(|s: &mut H, tx: &mut Tx| show(s, Edit::Closed, tx))
                .build(k)
                .key("project-chat-cancel"),
        );
    let line = match write {
        Write::Failed(message) => Some(failure(p, message)),
        Write::Idle | Write::Sending => None,
    };
    col().w_full().gap(8.0).children(line).child(buttons)
}
