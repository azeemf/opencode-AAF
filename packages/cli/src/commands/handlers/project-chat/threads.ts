import { Effect, Option } from "effect"
import { EOL } from "node:os"
import path from "node:path"
import { Commands } from "../../commands"
import { Runtime } from "../../../framework/runtime"
import { connect, findChatForDirectory, handleFailure, projectChatRpc, threadStatus, write } from "./shared"

function formatThreads(threads: ReadonlyArray<Parameters<typeof threadStatus>[0]>) {
  const rows = threads.map((thread) => [
    thread.id,
    threadStatus(thread),
    thread.title.replace(/[\r\n\t]/g, " "),
    (thread.summary ?? "").replace(/[\r\n\t]/g, " "),
  ])
  const widths = [0, 1, 2].map((index) => Math.max(...rows.map((row) => row[index].length)))
  return rows
    .map((row) =>
      [
        row[0].padEnd(widths[0]),
        row[1].padEnd(widths[1]),
        row[2].padEnd(widths[2]),
        row[3],
      ]
        .join("  ")
        .trimEnd(),
    )
    .join(EOL)
}

export default Runtime.handler(
  Commands.commands["project-chat"].commands.threads,
  (input) =>
    Effect.gen(function* () {
      const client = yield* connect()
      const rpc = projectChatRpc(client)
      const directory = path.resolve(Option.getOrUndefined(input.directory) ?? process.cwd())
      const chat = yield* Effect.tryPromise({
        try: () => findChatForDirectory(client, rpc, directory),
        catch: (cause) => cause,
      })
      const threads = (input.archived ? chat.threads : chat.threads.filter((thread) => thread.archived !== true)).toSorted(
        (a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id),
      )
      if (input.format === "json") {
        write(
          JSON.stringify(
            {
              id: chat.id,
              name: chat.name,
              sessionID: chat.sessionID,
              directory: chat.directory,
              threads,
            },
            null,
            2,
          ),
        )
        return
      }
      if (threads.length === 0) {
        write(input.archived ? "No threads." : "No active threads.")
        return
      }
      write(formatThreads(threads))
    }).pipe(Effect.catch((error) => Effect.sync(() => handleFailure(error)))),
)
