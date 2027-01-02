import { Effect } from "effect"
import { Commands } from "../../commands"
import { Runtime } from "../../../framework/runtime"
import { callRpc, connect, findThread, handleFailure, projectChatRpc, write } from "./shared"

export default Runtime.handler(
  Commands.commands["project-chat"].commands.unarchive,
  (input) =>
    Effect.gen(function* () {
      const client = yield* connect()
      const rpc = projectChatRpc(client)
      yield* Effect.tryPromise({
        try: async () => {
          const found = await findThread(rpc, input.threadID)
          return callRpc(() => rpc.unarchive({ id: found.chat.id, threadID: input.threadID }))
        },
        catch: (cause) => cause,
      })
      write(`Thread ${input.threadID} is restored to the active list.`)
    }).pipe(Effect.catch((error) => Effect.sync(() => handleFailure(error)))),
)
