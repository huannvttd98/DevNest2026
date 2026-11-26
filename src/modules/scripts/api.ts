import { call } from "@/lib/ipc";
import type { CredentialOverrides } from "@/modules/connections/types";

export interface ScriptOption {
  id: string;
  label: string;
  description: string;
}

export interface Script {
  id: string;
  /** Compiled into the app (read-only). User scripts are editable. */
  builtin: boolean;
  name: string;
  description: string;
  file_name: string;
  language: string;
  /** Needs root to read the server configuration (UI suggests running with sudo). */
  needs_root: boolean;
  /** Built-in scripts only. */
  options: ScriptOption[];
  /** Columns of the `|`-separated rows printed in "rows" mode; empty = raw output only. */
  columns: string[];
  content: string;
  updated_at: string | null;
}

export interface SaveScriptInput {
  name: string;
  description: string;
  content: string;
  needs_root: boolean;
  columns: string[];
}

export interface ExecOutput {
  exit_code: number | null;
  signal: string | null;
  stdout: string;
  stderr: string;
  truncated: boolean;
}

/** What to run: option ids for built-in scripts, free arguments for user scripts. */
export interface RunParams {
  options: string[];
  args: string[];
  sudo: boolean;
}

export const scriptsApi = {
  list: () => call<Script[]>("scripts_list"),
  create: (input: SaveScriptInput) => call<Script>("script_create", { input }),
  update: (id: string, input: SaveScriptInput) => call<Script>("script_update", { id, input }),
  remove: (id: string) => call<void>("script_delete", { id }),
  /** Upload the script to the terminal's server and run it in that terminal's shell. */
  run: (terminalId: string, scriptId: string, p: RunParams) =>
    call<void>("script_run", { terminalId, scriptId, options: p.options, args: p.args, sudo: p.sudo }),
  /** Run non-interactively on a saved connection (connects first if needed). */
  exec: (
    connectionId: string,
    scriptId: string,
    p: RunParams,
    overrides?: CredentialOverrides,
    saveOverrides?: boolean,
    runId?: string,
  ) =>
    call<ExecOutput>("script_exec", {
      connectionId,
      scriptId,
      options: p.options,
      args: p.args,
      sudo: p.sudo,
      overrides,
      saveOverrides,
      runId,
    }),
  /** Stop a running `exec` (terminates the remote script). */
  cancelExec: (runId: string) => call<boolean>("script_exec_cancel", { runId }),
};
