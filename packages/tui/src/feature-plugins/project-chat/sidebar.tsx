import type { Plugin } from "@opencode/plugin/tui"
import { createMemo, For, onMount, Show } from "solid-js"
import {
  canArchiveStatus,
  type Chat,
  chatForSession,
  FINISHED_LIMIT,
  isOpenStatus,
  orderedThreads,
  projectChatErrorMessage,
  projectChatLink,
  type ProjectChatState,
  STATUS_ORDER,
  statusColor,
  statusLabel,
  type Thread,
  visibleActiveThreads,
} from "./state"

export function SidebarProjectChat(props: {
  context: Plugin.Context
  state: ProjectChatState
  sessionID: string
}) {
  const theme = props.context.theme
  const [view, updateView] = props.context.storage.store("sidebar", { initial: { open: true } })
  const session = createMemo(() => props.context.data.session.get(props.sessionID))
  const directory = createMemo(
    () => props.context.location?.directory ?? props.context.data.location.default().directory,
  )
  const chat = createMemo(() => chatForSession(props.state.chats(), session(), directory()))
  const linked = createMemo(() => projectChatLink(session()?.metadata) !== undefined)
  const currentThread = createMemo(() =>
    chat()?.threads.find((thread) => thread.sessionID === props.sessionID),
  )

  onMount(() => props.state.ensureLoaded())

  const report = (cause: unknown) =>
    props.context.ui.toast.show({
      title: "Project chat",
      message: projectChatErrorMessage(cause),
      variant: "error",
    })
  const stop = (chat: Chat, thread: Thread) => {
    void props.state.stop(chat.id, thread.id).catch(report)
  }
  const archive = (chat: Chat, thread: Thread, archived: boolean) => {
    void (archived ? props.state.unarchive(chat.id, thread.id) : props.state.archive(chat.id, thread.id)).catch(report)
  }
  const openSession = (sessionID: string) => props.context.ui.router.navigate({ type: "session", sessionID })

  const counts = createMemo(() => {
    const threads = chat()?.threads ?? []
    const active = threads.filter((thread) => thread.archived !== true)
    return {
      active: active.length,
      archived: threads.length - active.length,
      byStatus: STATUS_ORDER.map((status) => ({
        status,
        count: active.filter((thread) => thread.status === status).length,
      })).filter((entry) => entry.count > 0),
    }
  })
  const badge = createMemo(() => {
    const waiting = counts().byStatus.find((entry) => entry.status === "waiting")?.count ?? 0
    if (waiting > 0) return { status: "waiting" as const, count: waiting }
    const working = counts().byStatus.find((entry) => entry.status === "working")?.count ?? 0
    if (working > 0) return { status: "working" as const, count: working }
    return undefined
  })
  const visible = createMemo(() =>
    visibleActiveThreads(chat()?.threads ?? [], props.state.allThreads(), props.sessionID),
  )
  const groups = createMemo(() =>
    STATUS_ORDER.flatMap((status) => {
      const rows = visible().filter((thread) => thread.status === status)
      return rows.length > 0 ? [{ status, rows }] : []
    }),
  )
  const finished = createMemo(
    () =>
      (chat()?.threads ?? []).filter(
        (thread) =>
          thread.archived !== true && (thread.status === "done" || thread.status === "stopped"),
      ).length,
  )
  const archivedRows = createMemo(() => orderedThreads((chat()?.threads ?? []).filter((thread) => thread.archived === true)))
  const shownArchived = createMemo(() => {
    if (props.state.showArchived()) return archivedRows()
    return archivedRows().filter((thread) => thread.sessionID === props.sessionID)
  })

  return (
    <Show
      when={chat()}
      fallback={
        <Show when={linked()}>
          <box>
            <text fg={theme.text.base}>
              <b>Project chat</b>
            </text>
            <text fg={theme.text.muted}>
              {props.state.error() ? "Project chat unavailable." : "Loading project chat…"}
            </text>
          </box>
        </Show>
      }
    >
      {(current) => (
        <box id="sidebar.project-chat">
          <box
            flexDirection="row"
            gap={1}
            onMouseDown={() => {
              void updateView((draft) => {
                draft.open = !draft.open
              }).catch((error) => console.error("Failed to persist project chat sidebar state", error))
            }}
          >
            <text fg={theme.text.base}>{view.open ? "▼" : "▶"}</text>
            <text fg={theme.text.base}>
              <b>Project chat</b>
            </text>
            <Show when={badge()}>
              {(value) => (
                <box flexDirection="row" gap={1} flexShrink={0}>
                  <text fg={statusColor(theme, value().status)}>●</text>
                  <text fg={statusColor(theme, value().status)}>{value().count}</text>
                </box>
              )}
            </Show>
          </box>
          <Show when={view.open}>
            <box gap={1} paddingTop={1}>
              <box
                id="sidebar.project-chat.open"
                flexDirection="row"
                gap={1}
                backgroundColor={current().sessionID === props.sessionID ? theme.background.raised.high : undefined}
                onMouseUp={() => openSession(current().sessionID)}
              >
                <text fg={current().sessionID === props.sessionID ? theme.text.formfield.selected : theme.text.muted}>
                  {current().sessionID === props.sessionID ? "▪" : "▣"}
                </text>
                <text fg={theme.text.base} wrapMode="none" truncate flexGrow={1} flexShrink={1} minWidth={0}>
                  {current().name}
                </text>
                <Show when={currentThread()}>
                  {(thread) => (
                    <text fg={statusColor(theme, thread().status)} wrapMode="none" flexShrink={0}>
                      {statusLabel(thread().status)}
                    </text>
                  )}
                </Show>
              </box>
              <box flexDirection="row" gap={1} paddingLeft={1}>
                <text fg={theme.text.muted}>Threads</text>
                <text fg={theme.text.faint}>
                  {counts().active} active{counts().archived > 0 ? ` · ${counts().archived} archived` : ""}
                </text>
              </box>
              <Show when={groups().length > 0} fallback={<text fg={theme.text.faint}>No active threads.</text>}>
                <For each={groups()}>
                  {(group) => (
                    <box gap={0}>
                      <box flexDirection="row" gap={1} paddingLeft={1}>
                        <text fg={statusColor(theme, group.status)}>●</text>
                        <text fg={theme.text.muted}>{statusLabel(group.status)}</text>
                        <text fg={theme.text.faint}>{group.rows.length}</text>
                      </box>
                      <For each={group.rows}>
                        {(thread) => (
                          <SidebarThreadRow
                            context={props.context}
                            chat={current()}
                            thread={thread}
                            current={thread.sessionID === props.sessionID}
                            onStop={() => stop(current(), thread)}
                            onArchive={() => archive(current(), thread, thread.archived === true)}
                          />
                        )}
                      </For>
                    </box>
                  )}
                </For>
              </Show>
              <Show when={finished() > FINISHED_LIMIT}>
                <box
                  id="sidebar.project-chat.more"
                  onMouseUp={() => props.state.toggleAllThreads()}
                >
                  <text fg={theme.text.muted}>
                    {props.state.allThreads() ? "Show fewer" : `Show all ${counts().active}`}
                  </text>
                </box>
              </Show>
              <Show when={archivedRows().length > 0}>
                <box
                  id="sidebar.project-chat.archived-toggle"
                  flexDirection="row"
                  gap={1}
                  onMouseUp={() => props.state.toggleShowArchived()}
                >
                  <text fg={theme.text.muted}>▤</text>
                  <text fg={theme.text.muted}>
                    {props.state.showArchived()
                      ? "Hide archived"
                      : `Show archived ${archivedRows().length}`}
                  </text>
                </box>
                <Show when={shownArchived().length > 0}>
                  <box gap={0}>
                    <box flexDirection="row" gap={1} paddingLeft={1}>
                      <text fg={theme.text.muted}>Archived</text>
                      <text fg={theme.text.faint}>{shownArchived().length}</text>
                    </box>
                    <For each={shownArchived()}>
                      {(thread) => (
                        <SidebarThreadRow
                          context={props.context}
                          chat={current()}
                          thread={thread}
                          current={thread.sessionID === props.sessionID}
                          onStop={() => stop(current(), thread)}
                          onArchive={() => archive(current(), thread, true)}
                        />
                      )}
                    </For>
                  </box>
                </Show>
              </Show>
              <Show when={current().threads.length === 0}>
                <text fg={theme.text.faint}>No threads yet. Ask in the project chat to start one.</text>
              </Show>
              <text fg={theme.text.faint}>Ask in the project chat to start or steer threads.</text>
            </box>
          </Show>
        </box>
      )}
    </Show>
  )
}

function SidebarThreadRow(props: {
  context: Plugin.Context
  chat: Chat
  thread: Thread
  current: boolean
  onStop: () => void
  onArchive: () => void
}) {
  const theme = props.context.theme
  const summary = () => props.thread.summary?.split(/\s+/).join(" ").trim()
  const open = () => {
    if (props.thread.sessionID) props.context.ui.router.navigate({ type: "session", sessionID: props.thread.sessionID })
  }
  return (
    <box
      id={`sidebar.project-chat.thread.${props.thread.id}`}
      flexDirection="column"
      paddingLeft={1}
      backgroundColor={props.current ? theme.background.raised.high : undefined}
    >
      <box
        flexDirection="row"
        gap={1}
        alignItems="center"
        onMouseUp={props.thread.sessionID ? open : undefined}
      >
        <text flexShrink={0} fg={statusColor(theme, props.thread.status)}>
          ●
        </text>
        <text fg={theme.text.base} wrapMode="none" truncate flexGrow={1} flexShrink={1} minWidth={0}>
          {props.thread.title}
        </text>
        <Show when={isOpenStatus(props.thread.status)}>
          <box
            id={`sidebar.project-chat.stop.${props.thread.id}`}
            flexShrink={0}
            onMouseUp={(event) => {
              event.stopPropagation()
              props.onStop()
            }}
          >
            <text fg={theme.text.muted}>■</text>
          </box>
        </Show>
        <Show when={props.thread.archived !== true && canArchiveStatus(props.thread.status)}>
          <box
            id={`sidebar.project-chat.archive.${props.thread.id}`}
            flexShrink={0}
            onMouseUp={(event) => {
              event.stopPropagation()
              props.onArchive()
            }}
          >
            <text fg={theme.text.muted}>▤</text>
          </box>
        </Show>
        <Show when={props.thread.archived}>
          <box
            id={`sidebar.project-chat.unarchive.${props.thread.id}`}
            flexShrink={0}
            onMouseUp={(event) => {
              event.stopPropagation()
              props.onArchive()
            }}
          >
            <text fg={theme.text.muted}>↩</text>
          </box>
        </Show>
      </box>
      <Show when={summary()}>
        {(value) => (
          <box paddingLeft={2}>
            <text fg={theme.text.faint} wrapMode="none" truncate>
              {value()}
            </text>
          </box>
        )}
      </Show>
    </box>
  )
}
