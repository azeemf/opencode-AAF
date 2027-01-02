import { OpenCode } from "@opencode/client"
import { Service } from "@opencode/client/effect/service"
import { ProjectChat } from "@opencode/schema/project-chat"
import { Effect } from "effect"
import path from "node:path"
import { ServerConnection } from "../../../services/server-connection"
import { errorMessage } from "../../../util/error"

export const connect = Effect.fn("cli.projectChat.connect")(function* () {
  const server = yield* ServerConnection.resolve()
  return OpenCode.make({ baseUrl: server.endpoint.url, headers: Service.headers(server.endpoint) })
})

export const projectChatRpc = (client: ReturnType<typeof OpenCode.make>) => client.rpc(ProjectChat.Definition)
export type ProjectChatRpc = ReturnType<typeof projectChatRpc>

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

function rpcErrorType(error: unknown) {
  if (!record(error)) return
  return typeof error.type === "string" ? error.type : undefined
}

function unavailable(error: unknown) {
  return rpcErrorType(error) === "rpc.unavailable"
}

export function failureMessage(error: unknown) {
  const type = rpcErrorType(error)
  if (type === "rpc.unavailable" || type === "rpc.method_not_found")
    return "This server doesn't have project chats. Update it to use them."
  if (error instanceof Error && /(?:^|\D)(?:404|405|501)(?:\D|$)/.test(error.message))
    return "This server doesn't have project chats. Update it to use them."
  return errorMessage(error)
}

export function handleFailure(error: unknown) {
  process.stderr.write(failureMessage(error) + "\n")
  process.exitCode = 1
}

export function write(text: string) {
  process.stdout.write(text.endsWith("\n") ? text : text + "\n")
}

/** Retries while the server is still loading the project-chat plugin. */
export async function callRpc<T>(call: () => Promise<T>, timeoutMs = 5_000) {
  const deadline = Date.now() + timeoutMs
  while (true) {
    try {
      return await call()
    } catch (error) {
      if (!unavailable(error) || Date.now() >= deadline) throw error
      await new Promise((resolve) => setTimeout(resolve, 100))
    }
  }
}

export function threadStatusLabel(status: ProjectChat.ThreadStatus) {
  if (status === "waiting") return "needs you"
  if (status === "working") return "working"
  if (status === "queued") return "queued"
  if (status === "failed") return "failed"
  if (status === "stopped") return "stopped"
  return "done"
}

export function threadStatus(thread: ProjectChat.Thread) {
  return thread.archived === true ? `${threadStatusLabel(thread.status)}, archived` : threadStatusLabel(thread.status)
}

export function chatLines(chat: ProjectChat.Overview) {
  const active = chat.threads.filter((thread) => thread.archived !== true)
  const archived = chat.threads.length - active.length
  const counts = (["waiting", "working", "queued", "failed", "stopped", "done"] as const)
    .map((status) => ({
      status,
      count: active.filter((thread) => thread.status === status).length,
    }))
    .filter((entry) => entry.count > 0)
    .map((entry) => `${entry.count} ${threadStatusLabel(entry.status)}`)
  return [
    `Chat: ${chat.name}`,
    `ID: ${chat.id}`,
    `Session: ${chat.sessionID}`,
    `Directory: ${chat.directory}`,
    `Limit: ${chat.limit}`,
    `Threads: ${active.length} active, ${archived} archived${counts.length ? ` (${counts.join(", ")})` : ""}`,
  ]
}

export async function findThread(rpc: ProjectChatRpc, threadID: string) {
  const chats = await callRpc(() => rpc.list({}))
  for (const chat of chats) {
    const thread = chat.threads.find((entry) => entry.id === threadID)
    if (thread) return { chat, thread }
  }
  throw new Error(`No thread ${threadID}. Run 'opencode project-chat list' to see project chats.`)
}

export async function findChatForDirectory(
  client: ReturnType<typeof OpenCode.make>,
  rpc: ProjectChatRpc,
  directory: string,
) {
  const resolved = path.resolve(directory)
  const chats = await callRpc(() => rpc.list({}))
  const exact = chats.find((chat) => path.resolve(chat.directory) === resolved)
  if (exact) return exact
  const location = await client.location.get({ location: { directory: resolved } }).catch(() => undefined)
  const projectID = location?.project.id
  const byProject = projectID
    ? chats.find((chat) => chat.id === projectID || chat.id.startsWith(`${projectID}:`))
    : undefined
  if (byProject) return byProject
  throw new Error(
    `No project chat for ${directory}. Run 'opencode project-chat open ${directory}' first.`,
  )
}
