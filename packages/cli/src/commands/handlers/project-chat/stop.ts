import { Effect } from "effect"
import { Commands } from "../../commands"
import { Runtime } from "../../../framework/runtime"
import { callRpc, connect, findThread, handleFailure, projectChatRpc, write } from "./shared"

export default Runtime.handler(
  Commands.commands["project-chat"].commands.stop,
  (input) =>
    Effect.gen(function* () {
      const client = yield* connect()
      const rpc = projectChatRpc(client)
      const thread = yield* Effect.tryPromise({
        try: async () => {
          const found = await findThread(rpc, input.threadID)
          const overview = await callRpc(() => rpc.stop({ id: found.chat.id, threadID: input.threadID }))
          return overview.threads.find((entry) => entry.id === input.threadID) ?? found.thread
        },
        catch: (cause) => cause,
      })
      write(`Thread ${input.threadID} is ${thread.status}.`)
    }).pipe(Effect.catch((error) => Effect.sync(() => handleFailure(error)))),
)
