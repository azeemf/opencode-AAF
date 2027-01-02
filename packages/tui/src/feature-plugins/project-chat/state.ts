import type { SessionInfo } from "@opencode/client"
import type { Plugin } from "@opencode/plugin/tui"
import { ProjectChat } from "@opencode/schema/project-chat"
import path from "path"
import { createSignal } from "solid-js"
import { errorMessage } from "../../util/error"
import { isRecord } from "../../util/record"

export type Chat = ProjectChat.Overview
export type Thread = ProjectChat.Thread
export type ThreadStatus = ProjectChat.ThreadStatus

export const STATUS_ORDER = [
  "waiting",
  "working",
  "queued",
  "failed",
  "stopped",
  "done",
] as const satisfies readonly ThreadStatus[]

/** Finished threads past the newest few stay folded until asked for, as in the desktop sidebar. */
export const FINISHED_LIMIT = 4

export function statusLabel(status: ThreadStatus) {
  if (status === "waiting") return "Needs you"
  if (status === "working") return "Working"
  if (status === "queued") return "Queued"
  if (status === "failed") return "Failed"
  if (status === "stopped") return "Stopped"
  return "Done"
}

export function statusColor(theme: Plugin.Context["theme"], status: ThreadStatus) {
  if (status === "waiting") return theme.text.feedback.warning.base
  if (status === "working") return theme.text.feedback.info.base
  if (status === "failed") return theme.text.feedback.error.base
  if (status === "done") return theme.text.feedback.success.base
  return theme.text.muted
}

export function isOpenStatus(status: ThreadStatus) {
  return status === "queued" || status === "working" || status === "waiting"
}

export function canArchiveStatus(status: ThreadStatus) {
  return status === "done" || status === "failed" || status === "stopped"
}

function isFoldedStatus(status: ThreadStatus) {
  return status === "done" || status === "stopped"
}

/** Newest first, matching the desktop thread lists. */
export function orderedThreads(threads: readonly Thread[]) {
  return threads.toSorted((a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id)).toReversed()
}

/** Active threads with older finished ones folded unless `all` is set; the open thread always shows. */
export function visibleActiveThreads(
  threads: readonly Thread[],
  all: boolean,
  currentSessionID: string | undefined,
) {
  const active = orderedThreads(threads.filter((thread) => thread.archived !== true))
  const finished = active.filter((thread) => isFoldedStatus(thread.status)).length
  if (all || finished <= FINISHED_LIMIT) return active
  let skip = finished - FINISHED_LIMIT
  return active.filter((thread) => {
    if (!isFoldedStatus(thread.status)) return true
    if (skip === 0) return true
    if (currentSessionID !== undefined && thread.sessionID === currentSessionID) return true
    skip--
    return false
  })
}

export function projectChatLink(metadata: unknown) {
  if (!isRecord(metadata) || !isRecord(metadata.projectChat)) return
  const value = metadata.projectChat
  if (typeof value.projectID !== "string") return
  return {
    projectID: value.projectID,
    ...(typeof value.threadID === "string" ? { threadID: value.threadID } : {}),
  }
}

function sameDirectory(a: string, b: string) {
  return path.resolve(a) === path.resolve(b)
}

export function chatForDirectory(chats: readonly Chat[], directory: string | undefined) {
  if (!directory) return
  return chats.find((chat) => sameDirectory(chat.directory, directory))
}

/** The chat of the session's project, whether the session is the chat, one of its threads, or another project session. */
export function chatForSession(
  chats: readonly Chat[],
  session: SessionInfo | undefined,
  directory?: string,
) {
  if (session) {
    const direct = chats.find(
      (chat) => chat.sessionID === session.id || chat.threads.some((thread) => thread.sessionID === session.id),
    )
    if (direct) return direct
    const link = projectChatLink(session.metadata)
    if (link) {
      const linked = chats.find((chat) => chat.id === link.projectID)
      if (linked) return linked
    }
    const project = chats.find((chat) => chat.id === session.projectID)
    if (project) return project
  }
  return chatForDirectory(chats, session?.location.directory ?? directory)
}

export function threadForSession(chat: Chat | undefined, sessionID: string) {
  return chat?.threads.find((thread) => thread.sessionID === sessionID)
}

export function rpcErrorType(error: unknown) {
  if (!isRecord(error)) return
  return typeof error.type === "string" ? error.type : undefined
}

export function isUnavailableRpc(error: unknown) {
  return rpcErrorType(error) === "rpc.unavailable"
}

export function isUnsupportedRpc(error: unknown) {
  const type = rpcErrorType(error)
  if (type === "rpc.unavailable" || type === "rpc.method_not_found") return true
  if (error instanceof Error && /(?:^|\D)(?:404|405|501)(?:\D|$)/.test(error.message)) return true
  return false
}

export function projectChatErrorMessage(error: unknown) {
  if (isUnsupportedRpc(error)) return "This server doesn't have project chats. Update it to use them."
  return errorMessage(error)
}

/** Retries while the server is still loading the project-chat plugin. */
export async function retryUnavailable<T>(call: () => Promise<T>, timeoutMs = 5_000) {
  const deadline = Date.now() + timeoutMs
  while (true) {
    try {
      return await call()
    } catch (error) {
      if (!isUnavailableRpc(error) || Date.now() >= deadline) throw error
      await new Promise((resolve) => setTimeout(resolve, 100))
    }
  }
}

export function createProjectChat(context: Plugin.Context) {
  const rpc = context.client.rpc(ProjectChat.Definition)
  const [chats, setChats] = createSignal<readonly Chat[]>([])
  const [loaded, setLoaded] = createSignal(false)
  const [loading, setLoading] = createSignal(false)
  const [error, setError] = createSignal<unknown>()
  const [showArchived, setShowArchived] = createSignal(false)
  const [allThreads, setAllThreads] = createSignal(false)
  let disposed = false
  let turn = 0
  let pending = false
  let retries = 0
  let retryTimer: ReturnType<typeof setTimeout> | undefined
  let refreshTimer: ReturnType<typeof setTimeout> | undefined

  const upsert = (overview: Chat) => {
    setChats((list) =>
      (list.some((chat) => chat.id === overview.id)
        ? list.map((chat) => (chat.id === overview.id ? overview : chat))
        : [...list, overview]
      ).toSorted((a, b) => b.createdAt - a.createdAt),
    )
    setLoaded(true)
    setError(undefined)
  }

  const scheduleRetry = () => {
    retries++
    if (retryTimer) clearTimeout(retryTimer)
    retryTimer = setTimeout(() => {
      retryTimer = undefined
      refresh()
    }, 3_000)
  }

  const refresh = () => {
    if (disposed) return
    if (loading()) {
      pending = true
      return
    }
    setLoading(true)
    const current = ++turn
    void rpc.list({}).then(
      (next) => {
        if (disposed || current !== turn) return
        setChats(next.toSorted((a, b) => b.createdAt - a.createdAt))
        setLoaded(true)
        setError(undefined)
        retries = 0
      },
      (cause) => {
        if (disposed || current !== turn) return
        setError(cause)
        if (isUnavailableRpc(cause) && retries < 5) scheduleRetry()
      },
    ).finally(() => {
      if (disposed || current !== turn) return
      setLoading(false)
      if (pending) {
        pending = false
        refresh()
      }
    })
  }

  const ensureLoaded = () => {
    if (!loaded() && !loading() && error() === undefined) refresh()
  }

  const openChat = async (directory: string) => {
    const overview = await retryUnavailable(() => rpc.open({ directory }))
    upsert(overview)
    return overview
  }

  const stop = async (chatID: string, threadID: string) => {
    const overview = await retryUnavailable(() => rpc.stop({ id: chatID, threadID }))
    upsert(overview)
    return overview
  }

  const archive = async (chatID: string, threadID: string) => {
    const overview = await retryUnavailable(() => rpc.archive({ id: chatID, threadID }))
    upsert(overview)
    return overview
  }

  const unarchive = async (chatID: string, threadID: string) => {
    const overview = await retryUnavailable(() => rpc.unarchive({ id: chatID, threadID }))
    upsert(overview)
    return overview
  }

  const unsubscribeChanged = rpc.events.on("changed", () => {
    if (disposed) return
    if (refreshTimer) clearTimeout(refreshTimer)
    refreshTimer = setTimeout(() => {
      refreshTimer = undefined
      refresh()
    }, 100)
  })
  const unsubscribeConnected = context.data.on("server.connected", () => {
    retries = 0
    setError(undefined)
    refresh()
  })

  return {
    chats,
    loaded,
    loading,
    error,
    showArchived,
    allThreads,
    setShowArchived,
    setAllThreads,
    toggleShowArchived: () => setShowArchived((value) => !value),
    toggleAllThreads: () => setAllThreads((value) => !value),
    refresh,
    ensureLoaded,
    openChat,
    stop,
    archive,
    unarchive,
    dispose() {
      disposed = true
      unsubscribeChanged()
      unsubscribeConnected()
      if (retryTimer) clearTimeout(retryTimer)
      if (refreshTimer) clearTimeout(refreshTimer)
    },
  }
}

export type ProjectChatState = ReturnType<typeof createProjectChat>
