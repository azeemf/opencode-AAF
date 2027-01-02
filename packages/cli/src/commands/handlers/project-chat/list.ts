import { Effect } from "effect"
import { EOL } from "node:os"
import { Commands } from "../../commands"
import { Runtime } from "../../../framework/runtime"
import { callRpc, chatLines, connect, handleFailure, projectChatRpc, write } from "./shared"

export default Runtime.handler(
  Commands.commands["project-chat"].commands.list,
  (input) =>
    Effect.gen(function* () {
      const client = yield* connect()
      const rpc = projectChatRpc(client)
      const chats = yield* Effect.tryPromise({
        try: () => callRpc(() => rpc.list({})),
        catch: (cause) => cause,
      })
      if (input.format === "json") {
        write(JSON.stringify(chats, null, 2))
        return
      }
      if (chats.length === 0) {
        write("No project chats.")
        return
      }
      write(chats.map((chat) => chatLines(chat).join(EOL)).join(EOL + EOL))
    }).pipe(Effect.catch((error) => Effect.sync(() => handleFailure(error)))),
)
