import { describe, expect } from "bun:test"
import { Effect, Layer, Schedule, Stream } from "effect"
import type { TextRequest } from "@opencode/ai/effect"
import { ChatCompletions } from "@opencode/ai/apis"
import { TestLLM } from "../../../ai/test/lib/testing"
import { AppNodeBuilder } from "@opencode/core/effect/app-node-builder"
import { LayerNodePlatform } from "@opencode/core/effect/app-node-platform"
import { Watcher } from "@opencode/core/filesystem/watcher"
import { Job } from "@opencode/core/job"
import { KV } from "@opencode/core/kv"
import { Location } from "@opencode/core/location"
import { LocationServiceMap } from "@opencode/core/location-service-map"
import { Project } from "@opencode/core/project"
import { Rpc } from "@opencode/core/rpc"
import { AbsolutePath } from "@opencode/core/schema"
import { Session } from "@opencode/core/session"
import { SessionRunnerModel } from "@opencode/core/session/runner/model"
import type { ProjectChat } from "@opencode/schema/project-chat"
import { LayerNode } from "@opencode/util/effect/layer-node"
import { Global } from "@opencode/util/global"
import { $ } from "bun"
import path from "path"
import { tempGlobalLayer } from "../fixture/global"
import { offlineModels } from "../fixture/models"
import { tmpdirScoped } from "../fixture/tmpdir"
import { testEffect } from "../lib/effect"
import { languageModel } from "../../../ai/test/lib/model"

const llmLayer = TestLLM.layer({ fallback: TestLLM.text("ok", "ok") })
const it = testEffect(
  Layer.merge(
    llmLayer,
    AppNodeBuilder.build(LayerNode.group([Session.node, Project.node, LocationServiceMap.node, Job.node, KV.node]), [
      Global.node.replace(tempGlobalLayer),
      offlineModels,
      Watcher.node.replace(Watcher.configured({ enabled: false })),
      LayerNodePlatform.aiClient.replace(llmLayer),
      SessionRunnerModel.node.replace(
        Layer.succeed(SessionRunnerModel.Service, {
          select: (session) => Effect.fail(new SessionRunnerModel.ModelNotSelectedError({ sessionID: session.id })),
          resolve: () =>
            Effect.succeed(
              SessionRunnerModel.resolved(
                languageModel({
                  id: "project",
                  provider: "test",
                  api: ChatCompletions.with({ baseURL: "https://api.openai.com/v1", metadataKey: "openai" }),
                }),
                {
                  capabilities: { tools: true, input: ["text"], output: ["text"] },
                  cost: [],
                  limit: { context: 200_000, output: 32_000 },
                },
              ),
            ),
        }),
      ),
    ]),
  ),
)

describe("project chat plugin", () => {
  it.live(
    "starts a thread in its own worktree and wakes the chat with its result",
    () =>
      Effect.gen(function* () {
        const directory = yield* repository()
        const seen = yield* model({ "Fix the parser": TestLLM.text("Fixed parser.ts", "fixed") })
        const project = yield* call(directory, "open", { directory })
        yield* call(directory, "update", { id: project.id, brief: "Use tabs." })

        yield* ask(project, "START Fix the parser")
        const { threads } = yield* until(directory, (item) => item.threads[0]?.status === "done")

        expect(threads).toHaveLength(1)
        expect(threads[0]).toMatchObject({ title: "Fix the parser", summary: "Fixed parser.ts", worktree: true })
        expect(threads[0]?.directory).not.toBe(directory)
        expect(yield* chat(project, "Fixed parser.ts")).toMatchObject([{ description: "Fix the parser: done" }])
        const thread = seen.find(
          (request) => request.last.includes("Fix the parser") && !request.tools.has("thread_start"),
        )
        expect(thread?.system).toContain("Use tabs.")
        // The chat splits up work and the thread does it.
        const coordinator = seen.find((request) => request.last.includes("START"))
        expect(coordinator?.tools.has("thread_start")).toBe(true)
        expect(coordinator?.tools.has("edit") || coordinator?.tools.has("write")).toBe(false)
        expect(thread?.tools.has("thread_start")).toBe(false)
      }),
    15_000,
  )

  it.live(
    "gives a project inside a repository the same folder in the thread's worktree",
    () =>
      Effect.gen(function* () {
        const root = yield* repository()
        const directory = path.join(root, "app")
        yield* Effect.promise(() =>
          $`mkdir app && touch app/a.txt && git add . && git -c user.name=t -c user.email=t@example.com commit -qm app`
            .cwd(root)
            .quiet(),
        )
        yield* model({ Nested: TestLLM.text("nested", "nested") })
        const project = yield* call(directory, "open", { directory })
        yield* ask(project, "START Nested")
        const { threads } = yield* until(directory, (item) => item.threads[0]?.status === "done")
        expect(threads[0]?.directory).toEndWith("/nested/app")
        expect(yield* Effect.promise(() => Bun.file(path.join(threads[0]?.directory ?? "", "a.txt")).exists())).toBe(
          true,
        )
      }),
    15_000,
  )

  it.live(
    "queues threads over the limit and starts them as others finish",
    () =>
      Effect.gen(function* () {
        const directory = yield* repository()
        const gate = Promise.withResolvers<void>()
        yield* model({
          First: Stream.concat(
            Stream.fromEffect(Effect.promise(() => gate.promise)).pipe(Stream.drain),
            Stream.fromIterable(TestLLM.text("one", "one")),
          ),
          Second: TestLLM.text("two", "two"),
        })
        const project = yield* call(directory, "open", { directory })
        yield* call(directory, "update", { id: project.id, limit: 1 })

        yield* ask(project, "START First")
        yield* until(directory, (item) => item.threads[0]?.status === "working")
        yield* ask(project, "START Second")
        const held = yield* until(directory, (item) => item.threads.length === 2)
        expect(held.threads.map((thread) => [thread.status, thread.sessionID === undefined])).toEqual([
          ["working", false],
          ["queued", true],
        ])
        gate.resolve()
        yield* until(directory, (item) => item.threads.every((thread) => thread.status === "done"))
      }),
    15_000,
  )

  it.live(
    "keeps threads running when the chat stops, and records a thread the user stops without waking the chat",
    () =>
      Effect.gen(function* () {
        const directory = yield* repository()
        const seen = yield* model({ Endless: TestLLM.hangAfter() })
        const sessions = yield* Session.Service
        const project = yield* call(directory, "open", { directory })
        yield* ask(project, "START Endless")
        const { threads } = yield* until(directory, (item) => item.threads[0]?.status === "working")
        const thread = Session.ID.make(threads[0]?.sessionID ?? "")
        yield* sessions.active.pipe(Effect.repeat({ until: (active) => active.has(thread), schedule: poll }))

        yield* ask(project, "HOLD")
        yield* until(directory, () => seen.some((request) => request.last.includes("HOLD")))
        expect(yield* sessions.interrupt(Session.ID.make(project.sessionID))).toBe(true)
        expect((yield* sessions.active).has(thread)).toBe(true)
        expect((yield* read(directory)).threads[0]?.status).toBe("working")

        yield* sessions.interrupt(thread)
        yield* until(directory, (item) => item.threads[0]?.status === "stopped")
        const inbox = yield* sessions
          .inbox(Session.ID.make(project.sessionID))
          .pipe(Effect.repeat({ until: (items) => items.length > 0, schedule: poll }))
        expect(inbox).toMatchObject([{ type: "synthetic", payload: { description: "Endless: stopped" } }])
        expect((yield* sessions.active).has(Session.ID.make(project.sessionID))).toBe(false)
      }),
    15_000,
  )

  it.live(
    "gives a project one chat, named after it, that survives its session being deleted",
    () =>
      Effect.gen(function* () {
        const directory = yield* repository()
        const sessions = yield* Session.Service
        const first = yield* call(directory, "open", { directory })
        expect(first.name).toBe(path.basename(directory))
        const chat = yield* sessions.get(Session.ID.make(first.sessionID))
        expect(first.id).toBe(chat.projectID)
        expect(yield* call(directory, "open", { directory })).toEqual(first)

        yield* call(directory, "update", { id: first.id, brief: "Use tabs." })
        yield* Project.Service.use((projects) => projects.update({ projectID: chat.projectID, name: "Renamed" }))
        yield* until(directory, (item) => item.name === "Renamed")

        yield* sessions.remove(chat.id)
        const again = yield* call(directory, "open", { directory })
        expect(again).toMatchObject({ id: first.id, name: "Renamed", brief: "Use tabs." })
        expect(again.sessionID).not.toBe(first.sessionID)
        expect(yield* list(directory)).toHaveLength(1)
      }),
    15_000,
  )

  it.live(
    "works in the project's folder without version control, and gives a changed brief to its threads",
    () =>
      Effect.gen(function* () {
        const directory = (yield* tmpdirScoped()).path
        const seen = yield* model({ Look: TestLLM.text("looked", "looked") })
        const project = yield* call(directory, "open", { directory })
        yield* ask(project, "START Look")
        const { threads } = yield* until(directory, (item) => item.threads[0]?.status === "done")
        expect(threads[0]).toMatchObject({ directory, worktree: false })

        yield* call(directory, "update", { id: project.id, brief: "Ship on Friday." })
        const sessions = yield* Session.Service
        yield* sessions.prompt({ sessionID: Session.ID.make(threads[0]?.sessionID ?? ""), text: "again" })
        yield* until(directory, () => seen.some((request) => request.last.includes("again")))
        expect(JSON.stringify(seen.find((request) => request.last.includes("again"))?.all)).toContain("Ship on Friday.")

        yield* call(directory, "remove", { id: project.id })
        expect(yield* list(directory)).toEqual([])
      }),
    15_000,
  )
})

const poll = Schedule.spaced("10 millis")

function repository() {
  return Effect.gen(function* () {
    const directory = (yield* tmpdirScoped()).path
    yield* Effect.promise(() =>
      $`git init -q && git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m init`
        .cwd(directory)
        .quiet(),
    )
    return directory
  })
}

/** Chat prompts of the form `START <title>` start a thread, and a thread's prompt picks its answer by title. */
function model(answers: Record<string, TestLLM.Response>) {
  const seen: Array<{ last: string; system: string; all: unknown; tools: Set<string> }> = []
  return TestLLM.Test.use((llm) =>
    llm.serve((request: TextRequest) => {
      const last = JSON.stringify(request.messages.at(-1))
      const tools = new Set(request.tools.map((tool) => tool.name))
      seen.push({ last, tools, system: JSON.stringify(request.system), all: [request.system, request.messages] })
      const start = /START ([\w ]+)/.exec(last)?.[1]
      if (start && tools.has("thread_start"))
        return TestLLM.toolCall(`call-${start}`, "thread_start", { title: start, prompt: start })
      if (last.includes("HOLD")) return TestLLM.hangAfter()
      const answer = Object.entries(answers).find(([title]) => last.includes(title) && !tools.has("thread_start"))
      return answer?.[1] ?? TestLLM.text("ok", "ok")
    }),
  ).pipe(Effect.as(seen))
}

function invoke(directory: string, method: string, input: unknown) {
  return Effect.scoped(
    Effect.gen(function* () {
      const locations = yield* LocationServiceMap.Service
      const context = yield* locations.contextEffect(Location.Ref.make({ directory: AbsolutePath.make(directory) }))
      return yield* Rpc.Service.use((rpc) => rpc.call("opencode.project-chat", method, input)).pipe(
        Effect.provide(context),
        // Plugins register while the Location boots.
        Effect.retry({ while: (error) => error.type === "rpc.unavailable", schedule: poll }),
      )
    }),
  ).pipe(Effect.timeout("10 seconds"), Effect.orDie)
}

function call(directory: string, method: string, input: unknown) {
  // SAFETY: every method these tests read a result from answers with an Overview.
  return invoke(directory, method, input).pipe(Effect.map((value) => value as ProjectChat.Overview))
}

function list(directory: string) {
  // SAFETY: the plugin's `list` output schema.
  return invoke(directory, "list", {}).pipe(Effect.map((value) => value as ProjectChat.Overview[]))
}

function read(directory: string) {
  return list(directory).pipe(Effect.map((projects) => projects[0]!))
}

function until(directory: string, done: (project: ProjectChat.Overview) => boolean) {
  return read(directory).pipe(
    Effect.repeat({ until: done, schedule: poll }),
    Effect.timeout("10 seconds"),
    Effect.orDie,
  )
}

function ask(project: ProjectChat.Overview, text: string) {
  return Session.Service.use((sessions) => sessions.prompt({ sessionID: Session.ID.make(project.sessionID), text }))
}

function chat(project: ProjectChat.Overview, text: string) {
  return Session.Service.use((sessions) =>
    sessions.messages({ sessionID: Session.ID.make(project.sessionID), order: "asc" }),
  ).pipe(
    Effect.map((messages) => messages.filter((item) => item.type === "synthetic" && item.text.includes(text))),
    Effect.repeat({ until: (messages) => messages.length > 0, schedule: poll }),
    Effect.timeout("10 seconds"),
    Effect.orDie,
  )
}
