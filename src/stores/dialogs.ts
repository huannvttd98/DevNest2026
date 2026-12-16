import { defineStore } from "pinia";
import { shallowRef } from "vue";
import type { HostKeyInfo } from "@/modules/connections/types";
import type { AuthPromptRequest } from "@/modules/ssh/authPrompts";

/** Promise-based modal dialogs rendered by <DialogHost>. One at a time. */
export type DialogRequest =
  | {
      kind: "confirm";
      title: string;
      message: string;
      confirmText?: string;
      danger?: boolean;
      resolve: (ok: boolean) => void;
    }
  | {
      kind: "input";
      title: string;
      label: string;
      value: string;
      placeholder?: string;
      confirmText?: string;
      resolve: (value: string | null) => void;
    }
  | {
      kind: "credential";
      secret: "password" | "passphrase";
      connectionName: string;
      username?: string;
      host?: string;
      incorrect?: boolean;
      allowSave: boolean;
      resolve: (r: { value: string; save: boolean } | null) => void;
    }
  | {
      kind: "hostKey";
      info: HostKeyInfo;
      changed: boolean;
      resolve: (trust: boolean) => void;
    }
  | {
      /** Question from the server during login (one-time code, ...). */
      kind: "authPrompt";
      request: AuthPromptRequest;
      resolve: (answers: string[] | null) => void;
    };

type Without<T> = T extends unknown ? Omit<T, "resolve" | "kind"> : never;

export const useDialogStore = defineStore("dialogs", () => {
  const current = shallowRef<DialogRequest | null>(null);
  const queue: DialogRequest[] = [];

  function open(req: DialogRequest) {
    if (current.value) queue.push(req);
    else current.value = req;
  }

  function close() {
    current.value = queue.shift() ?? null;
  }

  function confirm(opts: Without<Extract<DialogRequest, { kind: "confirm" }>>): Promise<boolean> {
    return new Promise((resolve) => open({ kind: "confirm", ...opts, resolve }));
  }

  function input(opts: Without<Extract<DialogRequest, { kind: "input" }>>): Promise<string | null> {
    return new Promise((resolve) => open({ kind: "input", ...opts, resolve }));
  }

  function credential(
    opts: Without<Extract<DialogRequest, { kind: "credential" }>>,
  ): Promise<{ value: string; save: boolean } | null> {
    return new Promise((resolve) => open({ kind: "credential", ...opts, resolve }));
  }

  function hostKey(info: HostKeyInfo, changed: boolean): Promise<boolean> {
    return new Promise((resolve) => open({ kind: "hostKey", info, changed, resolve }));
  }

  function authPrompt(request: AuthPromptRequest): Promise<string[] | null> {
    return new Promise((resolve) => open({ kind: "authPrompt", request, resolve }));
  }

  /** Remove matching dialogs (shown or queued) as if cancelled, e.g. when the request expired. */
  function dismiss(match: (d: DialogRequest) => boolean, cancel: (d: DialogRequest) => void) {
    for (let i = queue.length - 1; i >= 0; i--) {
      if (match(queue[i])) cancel(queue.splice(i, 1)[0]);
    }
    const d = current.value;
    if (d && match(d)) {
      close();
      cancel(d);
    }
  }

  return { current, close, confirm, input, credential, hostKey, authPrompt, dismiss };
});
