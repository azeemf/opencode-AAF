import { Effect, Option } from "effect"
import { EOL } from "node:os"
import path from "node:path"
import { Commands } from "../../commands"
import { Runtime } from "../../../framework/runtime"
import { callRpc, chatLines, connect, handleFailure, projectChatRpc, write } from "./shared"

export default Runtime.handler(
  Commands.commands["project-chat"].commands.open,
  (input) =>
    Effect.gen(function* () {
      const client = yield* connect()
      const rpc = projectChatRpc(client)
      const directory = path.resolve(Option.getOrUndefined(input.directory) ?? process.cwd())
      const chat = yield* Effect.tryPromise({
        try: () => callRpc(() => rpc.open({ directory })),
        catch: (cause) => cause,
      })
      if (input.format === "json") {
        write(JSON.stringify(chat, null, 2))
        return
      }
      write(chatLines(chat).join(EOL))
    }).pipe(Effect.catch((error) => Effect.sync(() => handleFailure(error)))),
)
