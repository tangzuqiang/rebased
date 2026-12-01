import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  CommandActionResult,
  CommandInput,
  CommandManagerEvent,
  CommandView,
  HostList,
  HostMutation,
  HostProfile,
  KillResult,
  Mutation,
  PortEntry,
  ProcessListResult,
  SystemMemoryInfo,
} from "./types";

function assertMutation(result: Mutation): Mutation {
  if (!result.success) throw new Error(result.message || "操作失败");
  return result;
}

function assertActions(results: CommandActionResult[]) {
  const failures = results.filter((item) => !item.success);
  if (failures.length) {
    throw new Error(failures.map((item) => `${item.id}: ${item.message || "操作失败"}`).join("\n"));
  }
  return results;
}

export const listPorts = () => invoke<PortEntry[]>("system_list_ports");
export const listProcesses = () => invoke<ProcessListResult>("system_list_processes");
export const getMemory = () => invoke<SystemMemoryInfo>("system_get_memory");
export const killProcesses = (pids: number[], force: boolean) =>
  invoke<KillResult[]>("system_kill_processes", { pids, force });

export const listHostProfiles = () => invoke<HostProfile[]>("hosts_list_profiles");
export const createHostProfile = (name: string) => invoke<HostProfile>("hosts_create_profile", { name });
export const renameHostProfile = async (id: string, name: string) =>
  assertMutation(await invoke<Mutation>("hosts_rename_profile", { id, name }));
export const deleteHostProfile = async (id: string) =>
  assertMutation(await invoke<Mutation>("hosts_delete_profile", { id }));
export const listHosts = (profileId?: string) =>
  invoke<HostList>("hosts_list", { profileId: profileId || null });
export const saveHosts = async (profileId: string | undefined, inputs: HostMutation[]) =>
  assertMutation(await invoke<Mutation>("hosts_save_many", { profileId: profileId || null, inputs }));
export const saveHost = async (profileId: string | undefined, id: string | undefined, input: HostMutation) =>
  assertMutation(await invoke<Mutation>("hosts_save", { profileId: profileId || null, id: id || null, input }));
export const deleteHost = async (profileId: string | undefined, id: string) =>
  assertMutation(await invoke<Mutation>("hosts_delete", { profileId: profileId || null, id }));
export const activateHostProfile = async (id: string) =>
  assertMutation(await invoke<Mutation>("hosts_activate_profile", { id }));

export const listCommands = () => invoke<CommandView[]>("command_list");
export const saveCommand = async (id: string | undefined, input: CommandInput) =>
  assertMutation(await invoke<Mutation>("command_save", { id: id || null, input }));
export const saveCommands = async (ids: string[], inputs: CommandInput[]) =>
  assertMutation(await invoke<Mutation>("command_save_many", { ids, inputs }));
export const deleteCommands = async (ids: string[]) =>
  assertMutation(await invoke<Mutation>("command_delete", { ids }));
export const reorderCommands = async (ids: string[]) =>
  assertMutation(await invoke<Mutation>("command_reorder", { ids }));
export const startCommands = async (ids: string[], restart = false) =>
  assertActions(await invoke<CommandActionResult[]>("command_start", { ids, restart }));
export const stopCommands = async (ids: string[]) =>
  assertActions(await invoke<CommandActionResult[]>("command_stop", { ids }));
export const listenCommandManager = (handler: (event: CommandManagerEvent) => void): Promise<UnlistenFn> =>
  listen<CommandManagerEvent>("command-manager-event", (event) => handler(event.payload));
