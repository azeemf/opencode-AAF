//! The project chats page, and the thread list beside a project's sessions.

use opencode_i18n::t;
use opencode_ui::focus::FocusExt as _;
use opencode_ui::palette::{Pal, kit};
use opencode_ui::scroller::scroller;
use opencode_ui::widgets::button;
use rune::{Align, Color, Direction, El, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::{ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextArea, TextInput};
use rune_theme_opencode::icons as ic;

use super::{Job, Load, Pane, Project, ProjectChatHost, Status, Thread, Write};

const HEADING: TextStyle = TextStyle::new(13.0, 530.0).lh(16.0).tracking(-0.04);
const TITLE: TextStyle = TextStyle::new(15.0, 560.0).lh(20.0).tracking(-0.13);
const BODY: TextStyle = TextStyle::new(13.0, 440.0).lh(20.0).tracking(-0.04);
const ROW: TextStyle = TextStyle::new(13.0, 440.0).lh(16.0).tracking(-0.04);
const SMALL: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
const LABEL: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0).tracking(-0.04);

/// The thread list's width beside a session, and the least room the two need together.
const BESIDE_W: f32 = 264.0;
pub const BESIDE_MIN_ROOM: f32 = 960.0;

/// `session`'s page with its project's threads next to it, or the page alone when `session`
/// belongs to no project.
pub fn beside<H: ProjectChatHost + 'static>(s: &H, p: &Pal, session: &str, page: El) -> El {
    let Some(project) = s.project_chat().project_of(session) else { return page };
    let chat = project.session.clone();
    let list = col()
        .key("project-chat-threads")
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
                .child(text(project.name.clone()).role("heading").level(2).font(HEADING).color(p.text).dir(Direction::Auto).truncate()),
        )
        .child(
            col().w_full().px(8.0).child(
                list_row(p, "project-chat-open-chat", t!("rune.projectChat.chat"), project.session == session)
                    .child(icon(&super::ICON, 14.0).color(p.icon_muted).a11y_hidden())
                    .child(text(t!("rune.projectChat.chat")).font(ROW).color(p.text).truncate().a11y_hidden())
                    .on_press(move |s: &mut H, tx: &mut Tx| s.open_session(&chat, tx)),
            ),
        )
        .child(scroller("project-chat-threads-scroll").build::<H>(
            p,
            viewport(),
            threads::<H>(p, project, Some(session)).px(8.0).pb(16.0),
        ));
    row()
        .key("project-chat-beside")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().key("project-chat-session").grow(1.0).shrink().min_w(0.0).h_full().child(page))
        .child(el().w(0.5).h_full().fill(p.border).a11y_hidden())
        .child(list)
}

pub fn page<H: ProjectChatHost + 'static>(s: &H, p: &Pal, panel_w: f32) -> El {
    let st = s.project_chat();
    let empty = st.projects.is_empty() && !matches!(st.pane, Pane::New { .. });
    let body = if empty {
        empty_state::<H>(p, &st.load)
    } else if panel_w >= 720.0 {
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(projects::<H>(s, p).w((panel_w * 0.26).clamp(220.0, 320.0)).h_full())
            .child(el().w(0.5).h_full().fill(p.border).a11y_hidden())
            .child(pane(s, p))
    } else {
        col().w_full().grow(1.0).min_h(0.0).child(projects::<H>(s, p).w_full().h_frac(0.35)).child(rule(p)).child(pane(s, p))
    };
    let mut header = row()
        .key("project-chat-header")
        .w_full()
        .h(48.0)
        .pl(16.0)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .child(s.collapsed_sidebar_slot())
        .child(text(t!("rune.projectChat.title")).role("heading").level(1).font(HEADING).color(p.text).truncate())
        .child(spacer());
    if s.header_window_drag() {
        header = header.window_drag_thresholded();
    }
    if !empty {
        header = header.child(
            IconButton::new(&ic::PLUS)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Large)
                .label(t!("rune.projectChat.new"))
                .on_press(|s: &mut H, tx: &mut Tx| super::start_new(s, tx))
                .build(&kit(p))
                .key("project-chat-new")
                .help(t!("rune.projectChat.new"))
                .no_window_drag(),
        );
    }
    col().key("project-chat-page").w_full().h_full().min_h(0.0).child(header).child(rule(p)).child(body)
}

fn viewport() -> El {
    col().w_full().grow(1.0).shrink().min_h(0.0)
}

fn rule(p: &Pal) -> El {
    el().w_full().h(0.5).fill(p.border).a11y_hidden()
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

fn projects<H: ProjectChatHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.project_chat();
    let shown = match &st.pane {
        Pane::New { .. } => None,
        _ => st.shown_project().map(|project| project.id.as_str()),
    };
    let rows = st.projects.iter().map(|project| {
        let id = project.id.clone();
        list_row(p, format!("project-chat-{}", project.id), &project.name, shown == Some(project.id.as_str()))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .a11y_hidden()
                    .child(text(project.name.clone()).font(ROW).color(p.text).dir(Direction::Auto).truncate())
                    .child(text(tally(project)).font(SMALL).color(p.faint).truncate()),
            )
            .on_press(move |s: &mut H, tx: &mut Tx| super::select(s, &id, tx))
    });
    col().key("project-chat-projects").min_h(0.0).child(scroller("project-chat-projects-scroll").build::<H>(
        p,
        viewport(),
        col().w_full().padding(8.0).gap(2.0).children(rows),
    ))
}

/// A project's most pressing count, for its row.
fn tally(project: &Project) -> String {
    let waiting = project.count(Status::Waiting);
    if waiting > 0 {
        return t!("rune.projectChat.count.waiting", count = waiting);
    }
    let working = project.count(Status::Working);
    if working > 0 {
        return t!("rune.projectChat.count.working", count = working);
    }
    t!("rune.projectChat.count.threads", count = project.threads.len())
}

fn pane<H: ProjectChatHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.project_chat();
    let content = match &st.pane {
        Pane::New { directory } => form(s, p, Some(directory)),
        Pane::Edit { .. } => form(s, p, None),
        Pane::Remove { id } => st.projects.iter().find(|project| project.id == *id).map_or_else(col, |project| remove(s, p, project)),
        Pane::Project => st.shown_project().map_or_else(col, |project| detail(s, p, project)),
    };
    col().key("project-chat-pane").grow(1.0).shrink().min_w(0.0).min_h(0.0).child(scroller("project-chat-pane-scroll").build::<H>(
        p,
        viewport(),
        col().w_full().items_center().child(content.w_full().max_w(720.0).px(24.0).py(24.0).gap(16.0)),
    ))
}

fn detail<H: ProjectChatHost + 'static>(s: &H, p: &Pal, project: &Project) -> El {
    let k = &kit(p);
    let (chat, edit, forget) = (project.session.clone(), project.id.clone(), project.id.clone());
    let actions = row()
        .gap(8.0)
        .center_y()
        .child(
            button(t!("rune.projectChat.openChat"), ButtonVariant::Submit)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut H, tx: &mut Tx| s.open_session(&chat, tx))
                .build(k)
                .key("project-chat-open"),
        )
        .child(
            button(t!("common.edit"), ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut H, tx: &mut Tx| super::start_edit(s, &edit, tx))
                .build(k)
                .key("project-chat-edit"),
        )
        .child(
            button(t!("common.delete"), ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    super::show(s.project_chat_mut(), Pane::Remove { id: forget.clone() });
                    tx.instant();
                })
                .build(k)
                .key("project-chat-delete"),
        );
    let brief = if project.brief.is_empty() { t!("rune.projectChat.brief.empty").to_owned() } else { project.brief.clone() };
    col()
        .key(format!("project-chat-detail-{}", project.id))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text(project.name.clone()).role("heading").level(2).font(TITLE).color(p.text).dir(Direction::Auto).wrap())
                .child(text(s.tilde(&project.directory)).font(SMALL).color(p.faint).dir(Direction::Ltr).truncate_head()),
        )
        .child(actions)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text(t!("rune.projectChat.brief")).font(LABEL).color(p.muted))
                .child(
                    text(brief)
                        .font(BODY)
                        .color(if project.brief.is_empty() { p.faint } else { p.text })
                        .dir(Direction::Auto)
                        .w_full()
                        .wrap_anywhere(),
                ),
        )
        .child(threads::<H>(p, project, None).mx(-8.0))
}

/// The project's threads by status, the ones that need the user first.
fn threads_group<H: ProjectChatHost + 'static>(p: &Pal, project: &Project, status: Status, session: Option<&str>) -> Option<El> {
    let rows: Vec<&Thread> = project.threads.iter().rev().filter(|thread| thread.status == status).collect();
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
            .children(rows.into_iter().map(|thread| thread_row::<H>(p, project, thread, session))),
    )
}

fn threads<H: ProjectChatHost + 'static>(p: &Pal, project: &Project, session: Option<&str>) -> El {
    let list = col().w_full().gap(8.0).pt(8.0);
    if project.threads.is_empty() {
        return list.child(text(t!("rune.projectChat.threads.empty")).font(BODY).color(p.faint).px(8.0).wrap());
    }
    list.children(Status::ALL.into_iter().filter_map(|status| threads_group::<H>(p, project, status, session)))
}

fn thread_row<H: ProjectChatHost + 'static>(p: &Pal, project: &Project, thread: &Thread, session: Option<&str>) -> El {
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
        let (id, stop) = (project.id.clone(), thread.id.clone());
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
    match thread.session.clone() {
        Some(session) => item.on_press(move |s: &mut H, tx: &mut Tx| s.open_session(&session, tx)),
        // A queued thread has nothing to open yet.
        None => item,
    }
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Waiting => t!("rune.projectChat.status.waiting"),
        Status::Working => t!("rune.projectChat.status.working"),
        Status::Queued => t!("rune.projectChat.status.queued"),
        Status::Failed => t!("rune.projectChat.status.failed"),
        Status::Stopped => t!("rune.projectChat.status.stopped"),
        Status::Done => t!("rune.projectChat.status.done"),
    }
}

fn dot(p: &Pal, status: Status) -> Color {
    match status {
        Status::Waiting => p.warning,
        Status::Working => p.info,
        Status::Failed => p.danger,
        Status::Done => p.success,
        Status::Queued | Status::Stopped => p.icon_faint,
    }
}

/// The form for a new project, which also picks its folder, or for an existing one's name and brief.
fn form<H: ProjectChatHost + 'static>(s: &H, p: &Pal, directory: Option<&String>) -> El {
    let st = s.project_chat();
    let k = &kit(p);
    let sending = st.write == Write::Sending;
    let mut form = col()
        .key("project-chat-form")
        .child(
            text(if directory.is_some() { t!("rune.projectChat.new") } else { t!("rune.projectChat.edit") })
                .role("heading")
                .level(2)
                .font(TITLE)
                .color(p.text),
        )
        .child(field(
            p,
            t!("rune.projectChat.name"),
            TextInput::new(&st.name)
                .label(t!("rune.projectChat.name"))
                .width(None)
                .disabled(sending)
                .on_edit(|s: &mut H| &mut s.project_chat_mut().name)
                .on_submit(|s: &mut H, tx: &mut Tx| super::submit(s, tx))
                .build(k)
                .key("project-chat-name"),
        ));
    if let Some(directory) = directory {
        let folders = s.folders().into_iter().enumerate().map(|(index, folder)| {
            let shown = s.tilde(&folder);
            let selected = folder == *directory;
            let mark = icon(&ic::CHECK, 14.0).color(if selected { p.icon } else { Color::TRANSPARENT }).a11y_hidden();
            list_row(p, format!("project-chat-folder-{index}"), &shown, selected)
                .child(text(shown).font(ROW).color(p.text).dir(Direction::Ltr).truncate_head().grow(1.0).shrink().min_w(0.0).a11y_hidden())
                .child(mark)
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    if let Pane::New { directory } = &mut s.project_chat_mut().pane {
                        directory.clone_from(&folder);
                    }
                    tx.instant();
                })
        });
        form = form.child(field(p, t!("rune.projectChat.folder"), col().w_full().gap(2.0).children(folders)));
    }
    form.child(field(
        p,
        t!("rune.projectChat.brief"),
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
    ))
    .child(confirm::<H>(
        p,
        &st.write,
        if directory.is_some() { t!("rune.projectChat.create") } else { t!("common.save") },
        ButtonVariant::Submit,
        st.name.text.trim().is_empty(),
    ))
}

fn remove<H: ProjectChatHost + 'static>(s: &H, p: &Pal, project: &Project) -> El {
    col()
        .key("project-chat-remove")
        .child(
            text(t!("rune.projectChat.remove.title", name = project.name.as_str()))
                .role("heading")
                .level(2)
                .font(TITLE)
                .color(p.text)
                .wrap(),
        )
        .child(text(t!("rune.projectChat.remove.description")).font(BODY).color(p.muted).wrap())
        .child(confirm::<H>(p, &s.project_chat().write, t!("common.delete"), ButtonVariant::Danger, false))
}

fn field(p: &Pal, label: &str, input: El) -> El {
    col().w_full().gap(6.0).child(text(label.to_owned()).font(LABEL).color(p.muted)).child(input)
}

fn confirm<H: ProjectChatHost + 'static>(p: &Pal, write: &Write, label: &str, variant: ButtonVariant, disabled: bool) -> El {
    let k = &kit(p);
    let sending = *write == Write::Sending;
    let buttons = row()
        .gap(8.0)
        .center_y()
        .child(
            button(label, if sending { ButtonVariant::Loading } else { variant })
                .control_size(ControlSize::Small)
                .disabled(disabled || sending)
                .on_press(|s: &mut H, tx: &mut Tx| super::submit(s, tx))
                .build(k)
                .key("project-chat-confirm"),
        )
        .child(
            button(t!("common.cancel"), ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(sending)
                .on_press(|s: &mut H, tx: &mut Tx| super::cancel(s, tx))
                .build(k)
                .key("project-chat-cancel"),
        );
    let line = match write {
        Write::Failed(message) => Some(text(message.clone()).role("alert").font(BODY).color(p.danger).w_full().wrap_anywhere()),
        Write::Idle | Write::Sending => None,
    };
    col().w_full().gap(8.0).children(line).child(buttons)
}

fn empty_state<H: ProjectChatHost + 'static>(p: &Pal, load: &Load) -> El {
    let (heading, description) = match load {
        Load::Idle | Load::Reading | Load::Retrying { .. } | Load::ReadingStale => (t!("common.loading"), None),
        Load::Loaded => (t!("rune.projectChat.empty.title"), Some(t!("rune.projectChat.empty.description").to_owned())),
        Load::Failed { message, .. } => (t!("rune.projectChat.failed"), Some(message.clone())),
        Load::Unsupported => (t!("rune.projectChat.unsupported"), None),
    };
    let mut inner = col()
        .w_full()
        .max_w(420.0)
        .px(24.0)
        .gap(8.0)
        .items_center()
        .child(icon(&super::ICON, 16.0).color(p.icon_muted).a11y_hidden())
        .child(text(heading).role("heading").level(2).font(TITLE).color(p.text).align(Align::Center).wrap())
        .children(description.map(|line| text(line).font(BODY).color(p.muted).align(Align::Center).wrap()));
    if *load == Load::Loaded {
        inner = inner.child(
            button(t!("rune.projectChat.new"), ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .icon(&ic::PLUS)
                .on_press(|s: &mut H, tx: &mut Tx| super::start_new(s, tx))
                .build(&kit(p))
                .key("project-chat-empty-new"),
        );
    }
    col().key("project-chat-empty").w_full().grow(1.0).min_h(0.0).center().child(inner)
}
