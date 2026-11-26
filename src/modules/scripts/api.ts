import { call } from "@/lib/ipc";
import type { CredentialOverrides } from "@/modules/connections/types";

export interface ScriptOption {
  id: string;
  label: string;
  description: string;
}

export interface Script {
  id: string;
  name: string;
  description: string;
  file_name: string;
  language: string;
  /** Needs root to read the server configuration (UI suggests running with sudo). */
  needs_root: boolean;
  options: ScriptOption[];
  /** Columns of the `|`-separated rows printed in "rows" mode; empty = raw output only. */
  columns: string[];
  content: string;
}

export interface ExecOutput {
  exit_code: number | null;
  signal: string | null;
  stdout: string;
  stderr: string;
  truncated: boolean;
}

export const scriptsApi = {
  list: () => call<Script[]>("scripts_list"),
  /** Upload the script to the terminal's server and run it in that terminal's shell. */
  run: (terminalId: string, scriptId: string, options: string[], sudo: boolean) =>
    call<void>("script_run", { terminalId, scriptId, options, sudo }),
  /** Run non-interactively on a saved connection (connects first if needed). */
  exec: (
    connectionId: string,
    scriptId: string,
    options: string[],
    sudo: boolean,
    overrides?: CredentialOverrides,
    saveOverrides?: boolean,
  ) => call<ExecOutput>("script_exec", { connectionId, scriptId, options, sudo, overrides, saveOverrides }),
};
