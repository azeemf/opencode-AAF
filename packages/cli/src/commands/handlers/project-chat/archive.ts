import { Effect } from "effect"
import { Commands } from "../../commands"
import { Runtime } from "../../../framework/runtime"
import { callRpc, connect, findThread, handleFailure, projectChatRpc, write } from "./shared"

export default Runtime.handler(
  Commands.commands["project-chat"].commands.archive,
  (input) =>
    Effect.gen(function* () {
      const client = yield* connect()
      const rpc = projectChatRpc(client)
      yield* Effect.tryPromise({
        try: async () => {
          const found = await findThread(rpc, input.threadID)
          return callRpc(() => rpc.archive({ id: found.chat.id, threadID: input.threadID }))
        },
        catch: (cause) => cause,
      })
      write(`Thread ${input.threadID} is archived.`)
    }).pipe(Effect.catch((error) => Effect.sync(() => handleFailure(error)))),
)
