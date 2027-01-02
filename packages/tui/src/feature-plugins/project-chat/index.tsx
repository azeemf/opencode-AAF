import { Plugin } from "@opencode/plugin/tui"
import { createMemo, onMount, Show } from "solid-js"
import { useTerminalDimensions } from "../../util/terminal-dimensions"
import { ProjectChatDialog } from "./dialog"
import { SidebarProjectChat } from "./sidebar"
import {
  chatForDirectory,
  createProjectChat,
  type ProjectChatState,
  projectChatErrorMessage,
  statusColor,
  statusLabel,
} from "./state"

function directoryFor(context: Plugin.Context) {
  const route = context.ui.router.current()
  const session = route.type === "session" ? context.data.session.get(route.sessionID) : undefined
  return (
    session?.location.directory ??
    context.location?.directory ??
    context.data.location.default().directory ??
    ""
  )
}

function ProjectChatCommands(props: { context: Plugin.Context; state: ProjectChatState }) {
  const openChat = () => {
    const target = directoryFor(props.context)
    void props.state
      .openChat(target)
      .then((overview) => {
        props.context.ui.dialog.clear()
        props.context.ui.router.navigate({ type: "session", sessionID: overview.sessionID })
      })
      .catch((cause) =>
        props.context.ui.toast.show({
          title: "Project chat",
          message: projectChatErrorMessage(cause),
          variant: "error",
        }),
      )
  }

  const showThreads = () => {
    const directory = directoryFor(props.context)
    props.state.refresh()
    props.context.ui.dialog.show(() => (
      <ProjectChatDialog context={props.context} state={props.state} directory={directory} />
    ))
  }

  props.context.keymap.layer(() => ({
    mode: "global",
    commands: [
      {
        id: "project.chat.open",
        title: "Project chat",
        description: "Open or create this project's chat session",
        group: "Session",
        palette: true,
        slash: { name: "project-chat", aliases: ["chat"] },
        run: openChat,
      },
      {
        id: "project.chat.threads",
        title: "Project threads",
        description: "View and manage this project's chat threads",
        group: "Session",
        palette: true,
        slash: { name: "threads", aliases: ["project-threads"] },
        run: showThreads,
      },
    ],
  }))
  return null
}

function ProjectChatFooter(props: { context: Plugin.Context; state: ProjectChatState }) {
  const theme = props.context.theme
  const dimensions = useTerminalDimensions()
  const directory = createMemo(
    () => props.context.location?.directory ?? props.context.data.location.default().directory,
  )
  const chat = createMemo(() => chatForDirectory(props.state.chats(), directory()))
  const active = createMemo(() => (chat()?.threads ?? []).filter((thread) => thread.archived !== true))
  const badge = createMemo(() => {
    const waiting = active().filter((thread) => thread.status === "waiting").length
    if (waiting > 0) return { status: "waiting" as const, count: waiting }
    const working = active().filter((thread) => thread.status === "working").length
    if (working > 0) return { status: "working" as const, count: working }
    return undefined
  })

  const dotColor = () => {
    const value = badge()
    return value ? statusColor(theme, value.status) : theme.text.muted
  }

  onMount(() => props.state.ensureLoaded())

  return (
    <Show when={chat()}>
      <box
        id="home.project-chat"
        gap={1}
        flexDirection="row"
        flexShrink={0}
        onMouseUp={() => props.context.keymap.dispatch("project.chat.threads")}
      >
        <text fg={theme.text.base}>
          <span style={{ fg: dotColor() }}>▣ </span>
          Project chat
          <Show when={badge()}>
            {(value) => (
              <span style={{ fg: statusColor(theme, value().status) }}>
                {" "}
                · {value().count} {statusLabel(value().status).toLowerCase()}
              </span>
            )}
          </Show>
        </text>
        <Show when={dimensions().width >= 80}>
          <text fg={theme.text.muted}>/threads</text>
        </Show>
      </box>
    </Show>
  )
}

export default Plugin.define({
  id: "opencode.project-chat.tui",
  setup(context) {
    const state = createProjectChat(context)
    context.ui.slot({
      append: "app",
      render: () => <ProjectChatCommands context={context} state={state} />,
    })
    context.ui.slot({
      append: "sidebar.content",
      render: (props) => <SidebarProjectChat context={context} state={state} sessionID={props.sessionID} />,
    })
    context.ui.slot({
      append: "home.footer.status",
      render: () => <ProjectChatFooter context={context} state={state} />,
    })
    return () => state.dispose()
  },
})
