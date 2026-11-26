import { call } from "@/lib/ipc";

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
  content: string;
}

export const scriptsApi = {
  list: () => call<Script[]>("scripts_list"),
  /** Upload the script to the terminal's server and run it in that terminal's shell. */
  run: (terminalId: string, scriptId: string, options: string[], sudo: boolean) =>
    call<void>("script_run", { terminalId, scriptId, options, sudo }),
};
