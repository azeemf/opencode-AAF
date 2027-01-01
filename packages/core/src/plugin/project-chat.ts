export * as ProjectChatPlugin from "./project-chat.js"

import { ToolFailure } from "@opencode/ai/effect"
import { define } from "@opencode/plugin/effect/plugin"
import { ProjectChat } from "@opencode/schema/project-chat"
import { AbsolutePath } from "@opencode/schema/schema"
import { FSUtil } from "@opencode/util/fs-util"
import { makeGlobalNode } from "@opencode/util/effect/app-node"
import { Cause, Clock, Context, Effect, Layer, Option, Schema, Stream } from "effect"
import path from "path"
import { KeyedMutex } from "../effect/keyed-mutex.js"
import { Environment } from "../environment/index.js"
import { Job } from "../job.js"
import { KV } from "../kv.js"
import { Location } from "../location.js"
import { Project } from "../project.js"
import { Session } from "../session.js"
import { SessionMessage } from "../session/message.js"
import { originKey } from "../tool/plugin/cross-session.js"
import { toolFailure } from "../tool/runtime.js"
import CHAT from "./project-chat/chat.txt"
import THREAD from "./project-chat/thread.txt"

const DEFAULT_LIMIT = 3
const REPORT_LIMIT = 6_000
const SUMMARY_LIMIT = 400
const metadataKey = "projectChat"
const CHAT_TOOLS = [
  "thread_start",
  "thread_list",
  "thread_read",
  "thread_message",
  "thread_stop",
  "thread_archive",
  "thread_unarchive",
  "project_brief",
]
const THREAD_TOOLS = ["thread_report"]

// Created on first use: Workers forbid random values while a module loads.
let processBoot: string | undefined
const boot = () => (processBoot ??= crypto.randomUUID())

// Threads run in worktrees, which are Locations with their own plugin instances, so a project's lock is shared per host.
export class Locks extends Context.Service<Locks, KeyedMutex.KeyedMutex<string>>()(
  "@opencode/ProjectChatPlugin.Locks",
) {}

export const locksNode = makeGlobalNode({
  service: Locks,
  layer: Layer.effect(Locks, KeyedMutex.make<string>()),
  deps: [],
})

type Info = ProjectChat.Project
type Thread = ProjectChat.Thread

const decodeProject = Schema.decodeUnknownOption(ProjectChat.Project)
const decodeThread = Schema.decodeUnknownOption(ProjectChat.Thread)
// A chat has no threadID.
const decodeLink = Schema.decodeUnknownOption(
  Schema.Struct({
    [metadataKey]: Schema.Struct({ projectID: Schema.String, threadID: Schema.optionalKey(Schema.String) }),
  }),
)
const link = (session: { readonly metadata?: unknown }) =>
  Option.getOrUndefined(decodeLink(session.metadata))?.[metadataKey]

const NonEmpty = Schema.String.check(Schema.isMinLength(1))
const ThreadID = NonEmpty.annotate({ description: "The thread's id, as thread_start and thread_list give it." })

export const Plugin = define({
  id: "opencode.project-chat",
  effect: Effect.fn("ProjectChatPlugin")(function* (ctx) {
    // Threads live in other directories of the server's own filesystem.
    if (!(yield* Environment.Service).local) return
    const sessions = yield* Session.Service
    const jobs = yield* Job.Service
    const projects = yield* Project.Service
    const locks = yield* Locks

    const projectKey = (id: string) => `project:${id}`
    const threadKey = (projectID: string, id: string) => `thread:${projectID}:${id}`

    const readProject = (id: string) =>
      ctx.storage.get(projectKey(id)).pipe(Effect.map((value) => Option.getOrUndefined(decodeProject(value))))
    const readProjects = Effect.fn("ProjectChatPlugin.readProjects")(function* () {
      const entries = yield* KV.scanAll(ctx.storage, projectKey(""), 100)
      return entries
        .flatMap((entry) => Option.toArray(decodeProject(entry.value)))
        .toSorted((a, b) => b.createdAt - a.createdAt)
    })
    const readThread = (projectID: string, id: string) =>
      ctx.storage.get(threadKey(projectID, id)).pipe(Effect.map((value) => Option.getOrUndefined(decodeThread(value))))
    const readThreads = Effect.fn("ProjectChatPlugin.readThreads")(function* (projectID: string) {
      const entries = yield* KV.scanAll(ctx.storage, threadKey(projectID, ""), 100)
      return entries
        .flatMap((entry) => Option.toArray(decodeThread(entry.value)))
        .toSorted((a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id))
    })

    // A thread this process never ran, and which is not running, was cut off when an earlier process ended. A server
    // that resumes its sessions starts it again, so this is only how it reads until then.
    const current = (thread: Thread, active: ReadonlySet<string>): Thread =>
      (thread.status === "working" || thread.status === "waiting") &&
      thread.boot !== boot() &&
      !(thread.sessionID && active.has(thread.sessionID))
        ? { ...thread, status: "stopped", summary: "The server restarted while this thread was working." }
        : thread

    const threadsOf = Effect.fn("ProjectChatPlugin.threadsOf")(function* (projectID: string) {
      const active = yield* sessions.active
      return (yield* readThreads(projectID)).map((thread) => current(thread, active))
    })

    const overview = Effect.fn("ProjectChatPlugin.overview")(function* (project: Info) {
      return { ...project, threads: yield* threadsOf(project.id) }
    })

    const changed = (id: string): Effect.Effect<void> =>
      Effect.suspend(() => rpc.events.emit("changed", { id })).pipe(
        Effect.catchCause((cause) => Effect.logWarning("failed to publish a project chat change", { id, cause })),
      )

    const writeThread = Effect.fn("ProjectChatPlugin.writeThread")(function* (thread: Thread) {
      const next = { ...thread, updatedAt: yield* Clock.currentTimeMillis }
      yield* ctx.storage.set(threadKey(thread.projectID, thread.id), next)
      yield* changed(thread.projectID)
      return next
    })

    const putInstructions = (project: Info, sessionID: string, role: string) =>
      Effect.gen(function* () {
        const id = Session.ID.make(sessionID)
        yield* ctx.session.instructions.entry.put({ sessionID: id, key: "project-chat", value: role })
        yield* ctx.session.instructions.entry.put({
          sessionID: id,
          key: "project-brief",
          value: `Project: ${project.name}\n\nProject brief:\n${project.brief || "(empty)"}`,
        })
      })

    const lastAnswer = Effect.fn("ProjectChatPlugin.lastAnswer")(function* (sessionID: Session.ID) {
      const messages = yield* sessions.messages({ sessionID, order: "desc", limit: 20 })
      const message = messages.find((message) => message.type === "assistant")
      if (message?.type !== "assistant") return { id: messages[0]?.id, text: "" }
      const text = message.content
        .flatMap((part) => (part.type === "text" ? [part.text] : []))
        .join("\n")
        .trim()
      return { id: message.id, text }
    })

    // The message ID comes from the event it reports, and a repeated ID returns the message already in the chat, so
    // a second report of the same event changes nothing.
    const deliverReport = Effect.fn("ProjectChatPlugin.deliverReport")(function* (
      project: Info,
      thread: Thread,
      answer: { readonly id: string; readonly text: string },
    ) {
      yield* ctx.session.synthetic({
        sessionID: Session.ID.make(project.sessionID),
        id: SessionMessage.ID.make(`msg_${answer.id.replace(/^msg_/, "")}_${thread.status}`),
        text: `<thread-report id="${thread.id}" status="${thread.status}" title="${escape(thread.title)}"${thread.directory ? ` directory="${escape(thread.directory)}"` : ""}>\n${escape(clip(answer.text, REPORT_LIMIT)) || "(no message)"}\n</thread-report>`,
        description: `${thread.title}: ${thread.status}`,
        metadata: { source: "project-chat", threadID: thread.id, sessionID: thread.sessionID },
        // The user stopped it, so the chat learns of it on its next turn instead of starting one.
        ...(thread.status === "stopped" ? { resume: false } : {}),
      })
    })

    const report = Effect.fn("ProjectChatPlugin.report")(function* (
      project: Info,
      thread: Thread,
      answer: { readonly id: string; readonly text: string },
    ) {
      yield* deliverReport(project, thread, answer).pipe(
        Effect.catchCause((cause) =>
          Effect.logWarning("failed to report a thread to its project chat", { threadID: thread.id, cause }),
        ),
      )
    })

    const launch = Effect.fn("ProjectChatPlugin.launch")(function* (project: Info, thread: Thread) {
      const chat = yield* sessions.get(Session.ID.make(project.sessionID))
      // Only folders under version control have worktrees listed. The project may be a folder inside one.
      const root = thread.worktree
        ? (yield* ctx.worktree.list({ projectID: chat.projectID }))
            .map((entry) => entry.directory)
            .filter((directory) => FSUtil.contains(directory, project.directory))
            .toSorted((a, b) => b.length - a.length)[0]
        : undefined
      const directory = root
        ? AbsolutePath.make(
            path.join(
              (yield* ctx.worktree.create({ projectID: chat.projectID, from: root, name: slug(thread.title) }))
                .directory,
              path.relative(root, project.directory),
            ),
          )
        : AbsolutePath.make(project.directory)
      const session = yield* sessions.create({
        location: Location.Ref.make({ directory }),
        title: thread.title,
        ...(chat.model === undefined ? {} : { model: chat.model }),
        metadata: { [metadataKey]: { projectID: project.id, threadID: thread.id } },
      })
      yield* putInstructions(project, session.id, THREAD)
      const working = yield* writeThread({
        ...thread,
        status: "working",
        worktree: root !== undefined,
        sessionID: session.id,
        directory,
        boot: boot(),
      })
      yield* ctx.session.prompt({
        sessionID: session.id,
        text: thread.prompt,
        metadata: { [originKey]: { sessionID: project.sessionID } },
      })
      return working
    })

    const attempt = (project: Info, thread: Thread) =>
      launch(project, thread).pipe(
        Effect.catch((error) =>
          Effect.gen(function* () {
            // A failure after the session was created keeps the session it got.
            const stored = (yield* readThread(project.id, thread.id)) ?? thread
            return yield* writeThread({ ...stored, status: "failed", summary: `Could not start: ${message(error)}` })
          }),
        ),
      )

    // Starts queued threads while there is room. Callers hold the project's lock.
    const pump = Effect.fn("ProjectChatPlugin.pump")(function* (project: Info) {
      while (true) {
        const threads = (yield* threadsOf(project.id)).filter((thread) => thread.archived !== true)
        const running = threads.filter((thread) => thread.status === "working" || thread.status === "waiting").length
        const next = threads.find((thread) => thread.status === "queued")
        if (!next || running >= project.limit) return
        const started = yield* attempt(project, next)
        if (started.status === "failed")
          yield* report(project, started, { id: `${started.id}_start`, text: started.summary ?? "" })
      }
    })

    // `update` returns undefined to leave the thread as it is.
    const settle = Effect.fn("ProjectChatPlugin.settle")(
      function* (
        projectID: string,
        threadID: string,
        update: (thread: Thread) => Partial<Thread> | undefined,
        answer?: { readonly id: string; readonly text: string },
      ) {
        const project = yield* readProject(projectID)
        const thread = yield* readThread(projectID, threadID)
        if (!project || !thread) return
        // Archived threads are put away, so a stale run event leaves them and their last state alone.
        if (thread.archived === true) return
        const patch = update(thread)
        if (!patch) return
        const next = yield* writeThread({ ...thread, ...patch })
        if (answer) yield* report(project, next, answer)
        yield* pump(project)
      },
      (effect, projectID) => locks.withLock(projectID)(effect),
    )

    // Background work is stopped on both sides of the interrupt, as in the interrupt tool.
    const interrupt = (sessionID: Session.ID): Effect.Effect<void> =>
      Effect.gen(function* () {
        yield* jobs.cancelSession(sessionID)
        yield* sessions.interrupt(sessionID)
        yield* jobs.cancelSession(sessionID)
        const children = yield* sessions.list({ parentID: sessionID, limit: 1000 }).pipe(Effect.orDie)
        yield* Effect.forEach(children.data, (child) => interrupt(child.id), { discard: true })
      })

    // Marked before the interrupt, so the interruption is not reported back to whoever asked for it.
    const stop = Effect.fn("ProjectChatPlugin.stop")(function* (thread: Thread) {
      if (thread.status !== "queued" && thread.status !== "working" && thread.status !== "waiting") return
      yield* settle(thread.projectID, thread.id, () => ({ status: "stopped", summary: "Stopped." }))
      if (thread.sessionID) yield* interrupt(Session.ID.make(thread.sessionID))
    })

    // Callers hold the project's lock. Only finished threads can be archived, and archiving keeps their status.
    const setArchived = Effect.fn("ProjectChatPlugin.setArchived")(function* (
      project: Info,
      threadID: string,
      archived: boolean,
    ) {
      const thread = yield* readThread(project.id, threadID)
      if (!thread) return { ok: false as const, reason: "missing" as const }
      if ((thread.archived === true) === archived) return { ok: true as const, thread, changed: false }
      if (archived && thread.status !== "done" && thread.status !== "failed" && thread.status !== "stopped")
        return { ok: false as const, reason: "active" as const, status: thread.status }
      const next = yield* writeThread({ ...thread, archived })
      return { ok: true as const, thread: next, changed: true }
    })

    const projectName = Effect.fn("ProjectChatPlugin.projectName")(function* (id: string, directory: string) {
      const info = (yield* projects.list({ archived: true })).find((project) => project.id === id)
      return info?.name || path.basename(info?.canonical ?? directory) || directory
    })

    // Chats made before they belonged to a project have IDs of their own, and are found by their folder.
    const existing = Effect.fn("ProjectChatPlugin.existing")(function* (id: string, directory: string) {
      const found = yield* readProject(id)
      if (found) return found
      return (yield* readProjects()).find((project) => project.directory === directory)
    })

    const open = Effect.fn("ProjectChatPlugin.open")(function* <E>(
      directory: string,
      invalid: (type: "invalid_directory", message: string, data: { directory: string }) => E,
    ) {
      const owner = yield* projects
        .resolve(AbsolutePath.make(directory), { persist: false })
        .pipe(
          Effect.catchCause((cause) => Effect.fail(invalid("invalid_directory", Cause.pretty(cause), { directory }))),
        )
      // Folders that no project of their own claims share one project, but not one chat.
      const id = owner.id === Project.ID.global ? `${owner.id}:${directory}` : owner.id
      return yield* locks.withLock(id)(
        Effect.gen(function* () {
          const found = yield* existing(id, directory)
          if (found) {
            const session = yield* sessions.get(Session.ID.make(found.sessionID)).pipe(Effect.option)
            if (Option.isSome(session)) {
              if (session.value.time.archived) yield* sessions.unarchive(session.value.id).pipe(Effect.ignore)
              return yield* overview(found)
            }
          }
          // The chat is new, or its session was deleted and the brief and the threads are still here.
          const now = yield* Clock.currentTimeMillis
          const name = found?.name ?? (yield* projectName(id, directory))
          const session = yield* sessions
            .create({
              location: Location.Ref.make({ directory: AbsolutePath.make(directory) }),
              title: name,
              metadata: { [metadataKey]: { projectID: found?.id ?? id } },
              // Changes belong in threads, which the user can follow and stop one by one.
              permissions: [{ action: "edit", resource: "*", effect: "deny" }],
            })
            .pipe(Effect.mapError((error) => invalid("invalid_directory", message(error), { directory })))
          const project: Info = {
            id,
            name,
            directory: session.location.directory,
            brief: "",
            limit: DEFAULT_LIMIT,
            createdAt: now,
            ...found,
            sessionID: session.id,
            updatedAt: now,
          }
          yield* putInstructions(project, session.id, CHAT).pipe(Effect.orDie)
          yield* ctx.storage.set(projectKey(project.id), project)
          yield* changed(project.id)
          return yield* overview(project)
        }),
      )
    })

    const update = Effect.fn("ProjectChatPlugin.update")(
      function* (id: string, patch: Partial<Pick<Info, "name" | "brief" | "limit">>) {
        const project = yield* readProject(id)
        if (!project) return
        const next = { ...project, ...patch, updatedAt: yield* Clock.currentTimeMillis }
        yield* ctx.storage.set(projectKey(id), next)
        yield* changed(id)
        if (next.name !== project.name || next.brief !== project.brief) {
          yield* putInstructions(next, next.sessionID, CHAT).pipe(Effect.ignore)
          yield* Effect.forEach(
            yield* readThreads(id),
            (thread) =>
              thread.sessionID ? putInstructions(next, thread.sessionID, THREAD).pipe(Effect.ignore) : Effect.void,
            { discard: true },
          )
        }
        yield* pump(next)
        return next
      },
      (effect, id) => locks.withLock(id)(effect),
    )

    const rpc = yield* ctx.rpc
      .register(ProjectChat.Definition, {
        list: () =>
          Effect.gen(function* () {
            return yield* Effect.forEach(yield* readProjects(), overview)
          }),
        open: (input, context) => open(input.directory, context.error),
        update: (input, context) =>
          Effect.gen(function* () {
            const { id, ...patch } = input
            const project = yield* update(id, patch)
            if (!project) return yield* Effect.fail(context.error("not_found", "Project not found", { id }))
            return yield* overview(project)
          }),
        remove: (input, context) =>
          Effect.gen(function* () {
            if (!(yield* readProject(input.id)))
              return yield* Effect.fail(context.error("not_found", "Project not found", { id: input.id }))
            const threads = yield* locks.withLock(input.id)(
              Effect.gen(function* () {
                const threads = yield* readThreads(input.id)
                yield* ctx.storage.remove(projectKey(input.id))
                yield* Effect.forEach(threads, (thread) => ctx.storage.remove(threadKey(input.id, thread.id)), {
                  discard: true,
                })
                return threads
              }),
            )
            yield* changed(input.id)
            yield* Effect.forEach(
              threads,
              (thread) =>
                thread.sessionID && (thread.status === "working" || thread.status === "waiting")
                  ? interrupt(Session.ID.make(thread.sessionID))
                  : Effect.void,
              { discard: true },
            )
            return {}
          }),
        stop: (input, context) =>
          Effect.gen(function* () {
            const project = yield* readProject(input.id)
            const thread = yield* readThread(input.id, input.threadID)
            if (!project || !thread)
              return yield* Effect.fail(context.error("not_found", "Thread not found", { id: input.threadID }))
            yield* stop(thread)
            return yield* overview(project)
          }),
        archive: (input, context) =>
          Effect.gen(function* () {
            const project = yield* readProject(input.id)
            if (!project) return yield* Effect.fail(context.error("not_found", "Project not found", { id: input.id }))
            const outcome = yield* locks.withLock(project.id)(setArchived(project, input.threadID, true))
            if (!outcome.ok) {
              if (outcome.reason === "missing")
                return yield* Effect.fail(context.error("not_found", "Thread not found", { id: input.threadID }))
              return yield* Effect.fail(
                context.error(
                  "invalid_state",
                  `Thread ${input.threadID} is still ${outcome.status}. Stop it before archiving it.`,
                  { id: input.threadID },
                ),
              )
            }
            return yield* overview(project)
          }),
        unarchive: (input, context) =>
          Effect.gen(function* () {
            const project = yield* readProject(input.id)
            if (!project) return yield* Effect.fail(context.error("not_found", "Project not found", { id: input.id }))
            const outcome = yield* locks.withLock(project.id)(setArchived(project, input.threadID, false))
            if (!outcome.ok)
              return yield* Effect.fail(context.error("not_found", "Thread not found", { id: input.threadID }))
            return yield* overview(project)
          }),
      })
      .pipe(Effect.orDie)

    // The thread a session belongs to, or the thread above it for a subagent. Only for threads of this Location, so
    // each event has one instance to handle it.
    const threadOf = Effect.fn("ProjectChatPlugin.threadOf")(function* (sessionID: string) {
      let session = yield* sessions.get(Session.ID.make(sessionID))
      const own = session.parentID === undefined
      while (session.parentID) session = yield* sessions.get(session.parentID)
      if (session.location.directory !== ctx.location.directory) return
      const found = link(session)
      if (!found?.threadID) return
      return { projectID: found.projectID, threadID: found.threadID, sessionID: session.id, own }
    })

    // What a thread left running when it last went quiet. Its own subagents and jobs wake it, so it has not finished.
    // A shell may be a server that never ends, so it does not hold the report back.
    const unfinished = new Set<string>()
    yield* ctx.session.hook("experimental.idle", (event) =>
      Effect.sync(() => {
        const waits = event.background.some((work) => work.kind !== "shell" && work.sessionID === event.sessionID)
        if (waits) unfinished.add(event.sessionID)
        else unfinished.delete(event.sessionID)
      }),
    )

    yield* ctx.event
      .subscribe({
        types: [
          "session.execution.started",
          "session.execution.succeeded",
          "session.execution.failed",
          "session.execution.interrupted",
          "permission.asked",
          "permission.replied",
          "form.created",
          "form.replied",
          "form.cancelled",
          "project.updated",
        ],
      })
      .pipe(
        Stream.runForEach((event) =>
          Effect.gen(function* () {
            // The chat and its threads are told the project's name.
            if (event.type === "project.updated") {
              const project = yield* readProject(event.data.id)
              const name = event.data.name || path.basename(event.data.canonical)
              if (project && name && project.name !== name) yield* update(project.id, { name })
              return
            }
            const thread = yield* threadOf(
              event.type === "form.created" ? event.data.form.sessionID : event.data.sessionID,
            )
            if (!thread) return
            const set = (
              change: (thread: Thread) => Partial<Thread> | undefined,
              answer?: { readonly id: string; readonly text: string },
            ) => settle(thread.projectID, thread.threadID, change, answer)

            if (event.type === "permission.asked" || event.type === "form.created") {
              const waiting =
                event.type === "permission.asked"
                  ? { id: event.data.id, text: waitingPermission(event.data) }
                  : { id: event.data.form.id, text: waitingForm(event.data.form) }
              return yield* set((item) => (item.status === "working" ? { status: "waiting" } : undefined), waiting)
            }
            if (event.type === "permission.replied" || event.type === "form.replied" || event.type === "form.cancelled")
              return yield* set((item) => (item.status === "waiting" ? { status: "working" } : undefined))
            // A subagent's own runs end inside the thread's work.
            if (!thread.own) return
            if (event.type === "session.execution.started")
              return yield* set((item) =>
                item.status === "working" && item.boot === boot() ? undefined : { status: "working", boot: boot() },
              )
            const answer = yield* lastAnswer(thread.sessionID)
            const id = answer.id ?? event.id
            if (event.type === "session.execution.succeeded") {
              if (unfinished.has(thread.sessionID)) return
              return yield* set(() => ({ status: "done", summary: clip(answer.text, SUMMARY_LIMIT) }), {
                id,
                text: answer.text,
              })
            }
            if (event.type === "session.execution.failed")
              return yield* set(() => ({ status: "failed", summary: event.data.error.message }), {
                id: event.id,
                text: `The thread failed: ${event.data.error.message}\n\nIts last message:\n${answer.text}`,
              })
            // A shutdown leaves the thread to the next process, and a superseded run has another behind it.
            if (event.data.reason === "shutdown" || event.data.reason === "superseded") return
            const stopped = yield* readThread(thread.projectID, thread.threadID)
            if (stopped?.status === "stopped") return
            yield* set(() => ({ status: "stopped", summary: "Stopped." }), {
              id: event.id,
              text: `The thread was stopped before it finished.\n\nIts last message:\n${answer.text}`,
            })
          }).pipe(Effect.catchCause((cause) => Effect.logWarning("failed to follow a project thread", { cause }))),
        ),
        Effect.forkScoped({ startImmediately: true }),
      )

    const chatProject = Effect.fn("ProjectChatPlugin.chatProject")(function* (sessionID: Session.ID) {
      const found = link(yield* sessions.get(sessionID))
      const project = found && !found.threadID ? yield* readProject(found.projectID) : undefined
      // A fork of the chat carries its metadata, but the project has one chat.
      return project?.sessionID === sessionID ? project : undefined
    })
    const requireProject = (sessionID: Session.ID) =>
      chatProject(sessionID).pipe(
        Effect.flatMap((project) =>
          project
            ? Effect.succeed(project)
            : Effect.fail(new ToolFailure({ message: "This session is not a project's chat." })),
        ),
      )
    const requireThread = Effect.fn("ProjectChatPlugin.requireThread")(function* (project: Info, id: string) {
      const thread = (yield* threadsOf(project.id)).find((thread) => thread.id === id)
      if (thread) return thread
      return yield* new ToolFailure({ message: `No thread ${id}. Use thread_list to see this project's threads.` })
    })

    // A thread session of this project, not a fork or one of its subagents.
    const threadSession = Effect.fn("ProjectChatPlugin.threadSession")(function* (sessionID: Session.ID) {
      const found = link(yield* sessions.get(sessionID))
      if (!found?.threadID) return
      const project = yield* readProject(found.projectID)
      const thread = yield* readThread(found.projectID, found.threadID)
      // Archived threads are put away and no longer report back to the chat.
      if (!project || !thread || thread.sessionID !== sessionID || thread.archived === true) return
      return { project, thread }
    })
    const requireThreadSession = (sessionID: Session.ID) =>
      threadSession(sessionID).pipe(
        Effect.flatMap((found) =>
          found
            ? Effect.succeed(found)
            : Effect.fail(new ToolFailure({ message: "This session is not a thread of a project's chat." })),
        ),
      )

    yield* ctx.session.hook("context", (event) =>
      Effect.gen(function* () {
        if (![...CHAT_TOOLS, ...THREAD_TOOLS].some((name) => name in event.tools)) return
        const project = yield* chatProject(event.sessionID).pipe(Effect.orElseSucceed(() => undefined))
        if (!project) for (const name of CHAT_TOOLS) delete event.tools[name]
        const thread = yield* threadSession(event.sessionID).pipe(Effect.orElseSucceed(() => undefined))
        if (!thread) for (const name of THREAD_TOOLS) delete event.tools[name]
      }),
    )

    yield* ctx.tool
      .transform((editor) => {
        editor.add({
          name: "thread_start",
          description:
            "Start a thread: a separate agent session that works on one piece of this project in the background and reports back here. When the project's thread limit is reached, the thread waits in a queue and starts by itself.",
          input: Schema.Struct({
            title: NonEmpty.annotate({ description: "Three to six words that name the work." }),
            prompt: NonEmpty.annotate({
              description: "Everything the thread needs. It sees this and the project brief, not this chat.",
            }),
            worktree: Schema.optionalKey(Schema.Boolean).annotate({
              description:
                "Give the thread its own copy of the code. Defaults to true. Use false only for work that changes no files.",
            }),
          }),
          output: ProjectChat.Thread,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const project = yield* requireProject(context.sessionID)
              const now = yield* Clock.currentTimeMillis
              const id = `thr_${crypto.randomUUID().replaceAll("-", "").slice(0, 12)}`
              const thread = yield* locks.withLock(project.id)(
                Effect.gen(function* () {
                  const queued = yield* writeThread({
                    id,
                    projectID: project.id,
                    title: input.title,
                    prompt: input.prompt,
                    status: "queued",
                    worktree: input.worktree ?? true,
                    createdAt: now,
                    updatedAt: now,
                  })
                  const running = (yield* threadsOf(project.id)).filter(
                    (thread) => thread.archived !== true && (thread.status === "working" || thread.status === "waiting"),
                  ).length
                  if (running >= project.limit) return queued
                  return yield* attempt(project, queued)
                }),
              )
              if (thread.status === "failed") return yield* new ToolFailure({ message: thread.summary ?? "Failed" })
              return {
                output: thread,
                content:
                  thread.status === "queued"
                    ? `Thread ${id} is queued. ${project.limit} threads are already working; it starts when one finishes.`
                    : `Started thread ${id} in ${thread.directory}. Its report will arrive here.`,
              }
            }).pipe(Effect.mapError(toolFailure("Unable to start the thread"))),
        })
        editor.add({
          name: "thread_list",
          description:
            "List this project's threads and their status. Archived threads are hidden unless include_archived is true.",
          input: Schema.Struct({
            include_archived: Schema.optionalKey(Schema.Boolean).annotate({
              description: "Include archived threads, which are hidden by default.",
            }),
          }),
          output: Schema.String,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const project = yield* requireProject(context.sessionID)
              const all = yield* threadsOf(project.id)
              if (all.length === 0) return { output: "This project has no threads yet." }
              const threads = input.include_archived ? all : all.filter((thread) => thread.archived !== true)
              if (threads.length === 0)
                return {
                  output: `This project has no active threads. ${all.length} archived; pass include_archived to list them.`,
                }
              return {
                output: threads
                  .map((thread) =>
                    [
                      `${thread.id} [${thread.status}${thread.archived === true ? ", archived" : ""}] ${thread.title}`,
                      thread.directory,
                      thread.summary,
                    ]
                      .filter(Boolean)
                      .join("\n  "),
                  )
                  .join("\n"),
              }
            }).pipe(Effect.mapError(toolFailure("Unable to list the threads"))),
        })
        editor.add({
          name: "thread_read",
          description: "Read a thread's latest message in full.",
          input: Schema.Struct({ thread: ThreadID }),
          output: Schema.String,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const thread = yield* requireThread(yield* requireProject(context.sessionID), input.thread)
              if (!thread.sessionID) return { output: `The thread is ${thread.status} and has not started.` }
              const answer = yield* lastAnswer(Session.ID.make(thread.sessionID))
              return { output: `[${thread.status}]\n${answer.text || "(no message yet)"}` }
            }).pipe(Effect.mapError(toolFailure("Unable to read the thread"))),
        })
        editor.add({
          name: "thread_message",
          description:
            "Send a message to a thread, to steer it while it works or to give it more work after it finished. It reports back again.",
          input: Schema.Struct({ thread: ThreadID, text: NonEmpty }),
          output: Schema.String,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const project = yield* requireProject(context.sessionID)
              const queued = yield* locks.withLock(project.id)(
                Effect.gen(function* () {
                  const thread = yield* requireThread(project, input.thread)
                  if (thread.archived === true)
                    return yield* new ToolFailure({
                      message: "The thread is archived. Unarchive it with thread_unarchive before sending it more work.",
                    })
                  if (thread.sessionID) return
                  if (thread.status !== "queued")
                    return yield* new ToolFailure({ message: "The thread never started. Start a new one." })
                  yield* writeThread({ ...thread, prompt: `${thread.prompt}\n\n${input.text}` })
                  return true
                }),
              )
              if (queued) return { output: "The thread is queued. The message was added to its prompt." }
              const thread = yield* requireThread(project, input.thread)
              if (thread.archived === true)
                return yield* new ToolFailure({
                  message: "The thread is archived. Unarchive it with thread_unarchive before sending it more work.",
                })
              yield* ctx.session.prompt({
                sessionID: Session.ID.make(thread.sessionID ?? ""),
                text: input.text,
                metadata: { [originKey]: { sessionID: context.sessionID } },
              })
              return { output: "Message delivered." }
            }).pipe(Effect.mapError(toolFailure("Unable to message the thread"))),
        })
        editor.add({
          name: "thread_stop",
          description: "Stop a thread. Its session and its changes stay, and thread_message can start it again.",
          input: Schema.Struct({ thread: ThreadID }),
          output: Schema.String,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const thread = yield* requireThread(yield* requireProject(context.sessionID), input.thread)
              yield* stop(thread)
              return { output: "Stopped." }
            }).pipe(Effect.mapError(toolFailure("Unable to stop the thread"))),
        })
        editor.add({
          name: "thread_archive",
          description:
            "Archive a finished thread (done, failed or stopped) so it leaves the active thread list. It stays readable with thread_read and thread_list include_archived, and thread_unarchive restores it. Stop a queued, working or waiting thread first.",
          input: Schema.Struct({ thread: ThreadID }),
          output: ProjectChat.Thread,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const project = yield* requireProject(context.sessionID)
              const outcome = yield* locks.withLock(project.id)(setArchived(project, input.thread, true))
              if (!outcome.ok) {
                if (outcome.reason === "missing")
                  return yield* new ToolFailure({
                    message: `No thread ${input.thread}. Use thread_list to see this project's threads.`,
                  })
                return yield* new ToolFailure({
                  message: `Thread ${input.thread} is still ${outcome.status}. Stop it first with thread_stop, then archive it.`,
                })
              }
              return {
                output: outcome.thread,
                content: outcome.changed
                  ? `Archived thread ${input.thread}. It is hidden from the active thread list and can be restored with thread_unarchive.`
                  : `Thread ${input.thread} is already archived.`,
              }
            }).pipe(Effect.mapError(toolFailure("Unable to archive the thread"))),
        })
        editor.add({
          name: "thread_unarchive",
          description:
            "Restore an archived thread to the active thread list. Its session and changes are unchanged.",
          input: Schema.Struct({ thread: ThreadID }),
          output: ProjectChat.Thread,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const project = yield* requireProject(context.sessionID)
              const outcome = yield* locks.withLock(project.id)(setArchived(project, input.thread, false))
              if (!outcome.ok)
                return yield* new ToolFailure({
                  message: `No thread ${input.thread}. Use thread_list to see this project's threads.`,
                })
              return {
                output: outcome.thread,
                content: outcome.changed
                  ? `Restored thread ${input.thread} to the active thread list.`
                  : `Thread ${input.thread} is not archived.`,
              }
            }).pipe(Effect.mapError(toolFailure("Unable to unarchive the thread"))),
        })
        editor.add({
          name: "thread_report",
          description:
            "Send a message to this project's chat: a question for the user, something that needs attention, or an important mid-work update. It wakes the coordinator, which tells the user. Your final response still reports the result when you finish.",
          input: Schema.Struct({
            text: NonEmpty.annotate({
              description: "What the project chat and user should know or decide.",
            }),
          }),
          output: Schema.String,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const found = yield* requireThreadSession(context.sessionID)
              yield* deliverReport(found.project, found.thread, {
                id: `${found.thread.id}_${context.id}`,
                text: input.text,
              })
              return { output: "Sent to the project chat." }
            }).pipe(Effect.mapError(toolFailure("Unable to report to the project chat"))),
        })
        editor.add({
          name: "project_brief",
          description:
            "Replace the project brief: the lasting facts, decisions and rules that this chat and every thread read. Send the whole brief, since what you leave out is removed.",
          input: Schema.Struct({ brief: Schema.String.check(Schema.isMaxLength(40_000)) }),
          output: Schema.String,
          options: { codemode: false },
          execute: (input, context) =>
            Effect.gen(function* () {
              const project = yield* requireProject(context.sessionID)
              yield* update(project.id, { brief: input.brief })
              return { output: "The project brief was replaced." }
            }).pipe(Effect.mapError(toolFailure("Unable to change the project brief"))),
        })
      })
      .pipe(Effect.orDie)

    // Threads left in the queue by an earlier process have no finishing thread to start them.
    yield* Effect.gen(function* () {
      const entries = yield* KV.scanAll(ctx.storage, projectKey(""), 100)
      yield* Effect.forEach(
        entries.flatMap((entry) => Option.toArray(decodeProject(entry.value))),
        (project) =>
          project.directory === ctx.location.directory ? locks.withLock(project.id)(pump(project)) : Effect.void,
        { discard: true },
      )
    }).pipe(
      Effect.catchCause((cause) => Effect.logWarning("failed to start queued project threads", { cause })),
      Effect.forkScoped,
    )
  }),
})

function clip(text: string, length: number) {
  return text.length > length ? `${text.slice(0, length - 1)}…` : text
}

function escape(text: string) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;")
}

// The title becomes a folder name, so it keeps nothing a path could give a meaning to.
function slug(title: string) {
  return (
    title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .slice(0, 40)
      .replace(/^-+|-+$/g, "") || "thread"
  )
}

function waitingPermission(request: {
  readonly action: string
  readonly resources: ReadonlyArray<string>
  readonly message?: string
}) {
  const resources = request.resources.length ? ` on ${request.resources.join(", ")}` : ""
  const message = request.message ? `\n${request.message}` : ""
  return `Needs attention: the thread is waiting for permission to ${request.action}${resources}.${message}`
}

function waitingForm(form: {
  readonly title: string
  readonly metadata?: Readonly<Record<string, unknown>>
  readonly fields: ReadonlyArray<{ readonly key: string; readonly title?: string; readonly description?: string }>
}) {
  const fields = form.fields.map((field) => {
    const title = field.title || field.key
    return field.description && field.description !== title ? `${title}: ${field.description}` : title
  })
  const questions = fields.length ? `\n${fields.map((field) => `- ${field}`).join("\n")}` : ""
  const what = form.metadata?.kind === "question" ? "asking you a question" : `waiting for input for "${form.title}"`
  return `Needs attention: the thread is ${what}.${questions}`
}

function message(error: unknown) {
  return error instanceof Error && error.message ? error.message : String(error)
}
