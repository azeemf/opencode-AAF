export * as ProjectChat from "./project-chat.js"

import { Schema } from "effect"
import { Rpc } from "./rpc.js"
import { optional } from "./schema.js"

export const ThreadStatus = Schema.Literals([
  /** Waiting for a free slot. It has no session yet. */
  "queued",
  "working",
  /** Stopped on a permission request or a question. */
  "waiting",
  "done",
  "failed",
  "stopped",
])
export type ThreadStatus = typeof ThreadStatus.Type

/** One piece of a project's work, in a session of its own. */
export interface Thread extends Schema.Schema.Type<typeof Thread> {}
export const Thread = Schema.Struct({
  id: Schema.String,
  projectID: Schema.String,
  title: Schema.String,
  prompt: Schema.String,
  status: ThreadStatus,
  /** Put away after it finished. Archived threads keep their status, stay readable, and can be restored. Absent means not archived. */
  archived: optional(Schema.Boolean),
  /** Whether to run in a worktree of its own. Folders outside version control always share the project's folder. */
  worktree: Schema.Boolean,
  sessionID: optional(Schema.String),
  directory: optional(Schema.String),
  /** The thread's latest answer, or what went wrong. */
  summary: optional(Schema.String),
  /** The server process that last ran the thread. */
  boot: optional(Schema.String),
  createdAt: Schema.Number,
  updatedAt: Schema.Number,
}).annotate({ identifier: "ProjectChat.Thread" })

export interface Project extends Schema.Schema.Type<typeof Project> {}
export const Project = Schema.Struct({
  /** OpenCode's own project ID: a project has one chat. */
  id: Schema.String,
  name: Schema.String,
  /** The folder the chat works in, and new worktrees start from. */
  directory: Schema.String,
  /** What every thread should know. The chat and each thread read it as instructions. */
  brief: Schema.String,
  /** The session that holds the project's chat. */
  sessionID: Schema.String,
  /** How many threads may work at once. */
  limit: Schema.Number,
  createdAt: Schema.Number,
  updatedAt: Schema.Number,
}).annotate({ identifier: "ProjectChat.Project" })

export const Overview = Schema.Struct({ ...Project.fields, threads: Schema.Array(Thread) }).annotate({
  identifier: "ProjectChat.Overview",
})
export interface Overview extends Schema.Schema.Type<typeof Overview> {}

const Limit = Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 10 }))
const errors = { not_found: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String })) }
const threadErrors = {
  ...errors,
  invalid_state: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String })),
}

/**
 * The project chat plugin's RPC. Chats belong to the server, not a Location, so any Location answers for all of
 * them. `changed` names the project to read again.
 */
export const Definition = Rpc.define({
  id: "opencode.project-chat",
  methods: {
    list: {
      input: Schema.toStandardSchemaV1(Schema.Struct({})),
      output: Schema.toStandardSchemaV1(Schema.Array(Overview)),
    },
    /** The chat of the project that owns `directory`, which is created when the project has none. */
    open: {
      input: Schema.toStandardSchemaV1(Schema.Struct({ directory: Schema.String })),
      output: Schema.toStandardSchemaV1(Overview),
      errors: {
        invalid_directory: Schema.toStandardSchemaV1(Schema.Struct({ directory: Schema.String })),
      },
    },
    update: {
      input: Schema.toStandardSchemaV1(
        Schema.Struct({
          id: Schema.String,
          brief: optional(Schema.String),
          limit: optional(Limit),
        }),
      ),
      output: Schema.toStandardSchemaV1(Overview),
      errors,
    },
    /** Forgets the chat, its brief and its threads, and stops the threads. The project and every session stay. */
    remove: {
      input: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String })),
      output: Schema.toStandardSchemaV1(Schema.Struct({})),
      errors,
    },
    stop: {
      input: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String, threadID: Schema.String })),
      output: Schema.toStandardSchemaV1(Overview),
      errors,
    },
    /** Puts a finished thread away. Threads that are still queued or running are refused. */
    archive: {
      input: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String, threadID: Schema.String })),
      output: Schema.toStandardSchemaV1(Overview),
      errors: threadErrors,
    },
    /** Restores an archived thread to the active list. */
    unarchive: {
      input: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String, threadID: Schema.String })),
      output: Schema.toStandardSchemaV1(Overview),
      errors,
    },
  },
  events: {
    changed: { schema: Schema.toStandardSchemaV1(Schema.Struct({ id: Schema.String })) },
  },
})
