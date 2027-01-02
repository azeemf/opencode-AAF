import type { Plugin } from "@opencode/plugin/tui"
import { createMemo, For, onMount, Show } from "solid-js"
import { useTheme } from "../../context/theme"
import { DialogSelect, type DialogSelectOption, type DialogSelectProps } from "../../ui/dialog-select"
import {
  canArchiveStatus,
  type Chat,
  chatForSession,
  isOpenStatus,
  orderedThreads,
  projectChatErrorMessage,
  type ProjectChatState,
  STATUS_ORDER,
  statusColor,
  statusLabel,
  type Thread,
  threadForSession,
} from "./state"

type DialogValue =
  | { type: "chat" }
  | { type: "open" }
  | { type: "thread"; id: string }
  | { type: "archived-toggle" }

type Option = DialogSelectOption<DialogValue>

export function ProjectChatDialog(props: {
  context: Plugin.Context
  state: ProjectChatState
  directory?: string
}) {
  const theme = useTheme().surface("dialog")
  const route = () => props.context.ui.router.current()
  const session = createMemo(() => {
    const current = route()
    return current.type === "session" ? props.context.data.session.get(current.sessionID) : undefined
  })
  const currentSessionID = createMemo(() => {
    const current = route()
    return current.type === "session" ? current.sessionID : undefined
  })
  const directory = createMemo(
    () =>
      props.directory ??
      session()?.location.directory ??
      props.context.location?.directory ??
      props.context.data.location.default().directory,
  )
  const chat = createMemo(() => chatForSession(props.state.chats(), session(), directory()))
  const currentValue = createMemo<DialogValue | undefined>(
    () => {
      const current = chat()
      if (!current) return { type: "open" }
      if (current.sessionID === currentSessionID()) return { type: "chat" }
      const thread = threadForSession(current, currentSessionID() ?? "")
      return thread ? { type: "thread", id: thread.id } : undefined
    },
    undefined,
    {
      equals: (a, b) =>
        a?.type === b?.type &&
        (a?.type !== "thread" || (a.type === "thread" && b?.type === "thread" && a.id === b.id)),
    },
  )

  onMount(() => {
    props.context.ui.dialog.set({ size: "large" })
    props.state.ensureLoaded()
  })

  const report = (cause: unknown) =>
    props.context.ui.toast.show({
      title: "Project chat",
      message: projectChatErrorMessage(cause),
      variant: "error",
    })

  const openSession = (sessionID: string) => {
    props.context.ui.dialog.clear()
    props.context.ui.router.navigate({ type: "session", sessionID })
  }

  const openDirectory = () => {
    const target = directory()
    void props.state
      .openChat(target)
      .then((overview) => openSession(overview.sessionID))
      .catch(report)
  }

  const threadOption = (chat: Chat, thread: Thread, category: string): Option => ({
    value: { type: "thread", id: thread.id },
    title: thread.title,
    description: thread.summary?.split(/\s+/).join(" ").trim() || undefined,
    category,
    titleWidth: 38,
    current: thread.sessionID !== undefined && thread.sessionID === currentSessionID(),
    gutter: () => <text fg={statusColor(theme, thread.status)}>●</text>,
  })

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

  const options = createMemo((): Option[] => {
    const current = chat()
    if (!current) {
      return [
        {
          value: { type: "open" },
          title: "Open project chat",
          description: props.state.error()
            ? projectChatErrorMessage(props.state.error())
            : "Create this project's chat and open it",
          category: "Project chat",
          gutter: () => <text fg={theme.text.muted}>▣</text>,
        },
      ]
    }
    const list: Option[] = [
      {
        value: { type: "chat" },
        title: "Project chat",
        description: `${current.name} · limit ${current.limit}`,
        category: "Chat",
        current: current.sessionID === currentSessionID(),
        gutter: () => <text fg={theme.text.muted}>▣</text>,
      },
    ]
    const active = orderedThreads(current.threads.filter((thread) => thread.archived !== true))
    for (const status of STATUS_ORDER) {
      const rows = active.filter((thread) => thread.status === status)
      if (rows.length === 0) continue
      const category = `${statusLabel(status)} · ${rows.length}`
      for (const thread of rows) list.push(threadOption(current, thread, category))
    }
    const archived = orderedThreads(current.threads.filter((thread) => thread.archived === true))
    const shownArchived = props.state.showArchived()
      ? archived
      : archived.filter((thread) => thread.sessionID === currentSessionID())
    if (archived.length > 0 || shownArchived.length > 0) {
      list.push({
        value: { type: "archived-toggle" },
        title: props.state.showArchived() ? "Hide archived" : `Show archived (${archived.length})`,
        category: "Archived",
        gutter: () => <text fg={theme.text.muted}>▤</text>,
      })
      for (const thread of shownArchived) list.push(threadOption(current, thread, "Archived"))
    }
    return list
  })

  const selectedThread = (option: DialogSelectOption<DialogValue> | undefined) => {
    if (!option) return
    const value = option.value
    if (value.type !== "thread") return
    const current = chat()
    const thread = current?.threads.find((entry) => entry.id === value.id)
    if (!current || !thread) return
    return { chat: current, thread }
  }

  const actions = createMemo(
    (): NonNullable<DialogSelectProps<DialogValue>["actions"]> => [
      {
        command: "dialog.project_chat.stop",
        title: "stop thread",
        bind: "ctrl+s",
        selection: "required",
        disabled: (option) => {
          const found = selectedThread(option)
          return !found || !isOpenStatus(found.thread.status)
        },
        onTrigger: (option) => {
          const found = selectedThread(option)
          if (!found) return
          void props.state.stop(found.chat.id, found.thread.id).catch(report)
        },
      },
      {
        command: "dialog.project_chat.archive",
        title: (option) => {
          const found = selectedThread(option)
          return found?.thread.archived ? "unarchive thread" : "archive thread"
        },
        bind: "ctrl+a",
        selection: "required",
        disabled: (option) => {
          const found = selectedThread(option)
          if (!found) return true
          return !found.thread.archived && !canArchiveStatus(found.thread.status)
        },
        onTrigger: (option) => {
          const found = selectedThread(option)
          if (!found) return
          const call = found.thread.archived
            ? props.state.unarchive(found.chat.id, found.thread.id)
            : props.state.archive(found.chat.id, found.thread.id)
          void call.catch(report)
        },
      },
      {
        command: "dialog.project_chat.archive_toggle",
        title: () => (props.state.showArchived() ? "hide archived" : "show archived"),
        bind: "ctrl+o",
        selection: "none",
        hidden: counts().archived === 0,
        onTrigger: () => props.state.toggleShowArchived(),
      },
    ],
  )

  const title = () => {
    const current = chat()
    return current ? `Project chat · ${current.name}` : "Project chat"
  }

  return (
    <DialogSelect
      title={title()}
      placeholder="Search threads"
      options={options()}
      current={currentValue()}
      preserveSelection
      actions={actions()}
      onSelect={(option) => {
        const value = option.value
        if (value.type === "archived-toggle") return props.state.toggleShowArchived()
        if (value.type === "open") return openDirectory()
        if (value.type === "chat") {
          const current = chat()
          if (current) openSession(current.sessionID)
          return
        }
        const found = selectedThread(option)
        if (!found) return
        if (!found.thread.sessionID) {
          props.context.ui.toast.show({
            message: "This thread has not started yet.",
            variant: "info",
          })
          return
        }
        openSession(found.thread.sessionID)
      }}
      footer={
        <Show when={chat()}>
          {(current) => (
            <box flexDirection="column" gap={0} flexShrink={1} minWidth={0}>
              <Show when={counts().byStatus.length > 0 || counts().archived > 0}>
                <box flexDirection="row" flexWrap="wrap" columnGap={1}>
                  <For each={counts().byStatus}>
                    {(entry) => (
                      <text fg={statusColor(theme, entry.status)}>
                        ● {statusLabel(entry.status)} {entry.count}
                      </text>
                    )}
                  </For>
                  <Show when={counts().archived > 0}>
                    <text fg={theme.text.muted}>Archived {counts().archived}</text>
                  </Show>
                </box>
              </Show>
              <Show when={current().brief.trim()}>
                <text fg={theme.text.muted} wrapMode="none" truncate>
                  Brief: {current().brief.split(/\s+/).join(" ")}
                </text>
              </Show>
              <Show when={props.state.error()}>
                <text fg={theme.text.feedback.error.base} wrapMode="none" truncate>
                  {projectChatErrorMessage(props.state.error())}
                </text>
              </Show>
              <Show when={current().threads.length === 0}>
                <text fg={theme.text.faint}>No threads yet. Ask in the project chat to start one.</text>
              </Show>
            </box>
          )}
        </Show>
      }
    />
  )
}
