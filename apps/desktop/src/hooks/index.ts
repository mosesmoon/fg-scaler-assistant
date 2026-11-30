// The shared hooks the screens are built on. Import from "../hooks".

export { useRpc, type CallMethodName, type RefetchTrigger, type RpcState, type UseRpcOptions } from "./useRpc";
export { useTask, type TaskState, type TaskStatus, type UseTask } from "./useTask";
export { emptyFilter, isUnfiltered, useGames, type GameFilter, type UseGames } from "./useGames";
export { useRuntime, type UseRuntime } from "./useRuntime";
export { useSettings, type UseSettings } from "./useSettings";
export {
  runWithConfirmations,
  useConfirmations,
  type AskConfirmation,
  type Confirmation,
  type ConfirmationOptions,
  type ConfirmedOutcome,
  type UseConfirmations,
} from "./useConfirmations";
export { useClient } from "../client";
export { errorMessage, useErrorMessage } from "../errors";
