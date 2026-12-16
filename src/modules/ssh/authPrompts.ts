import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { call } from "@/lib/ipc";
import { useDialogStore } from "@/stores/dialogs";

export interface AuthPromptField {
  prompt: string;
  /** false: secret input (code, password) – mask it. */
  echo: boolean;
}

/** A question the SSH server asks during login (keyboard-interactive / second factor). */
export interface AuthPromptRequest {
  request_id: string;
  /** Connection name. */
  label: string;
  host: string;
  port: number;
  username: string;
  name: string;
  instructions: string;
  fields: AuthPromptField[];
}

/** Label for an input: "(root@host) Verification code: " → "Verification code". */
export function promptLabel(prompt: string): string {
  return (
    prompt
      .replace(/^\([^)]*\)\s*/, "")
      .trim()
      .replace(/:$/, "")
      .trim() || "Answer"
  );
}

type PromptEvent = ({ type: "open" } & AuthPromptRequest) | { type: "closed"; request_id: string };

export const authPromptApi = {
  /** `answers = null` cancels the login. Resolves `false` when the login stopped waiting. */
  respond: (requestId: string, answers: string[] | null) => call<boolean>("ssh_auth_respond", { requestId, answers }),
};

/** Show the server's questions as dialogs while a connect is waiting (main window only). */
export function listenAuthPrompts(): Promise<UnlistenFn> {
  const dialogs = useDialogStore();
  return listen<PromptEvent>("ssh://auth-prompt", async ({ payload }) => {
    if (payload.type === "closed") {
      // The login ended first (stopped, timed out, server closed): drop its dialog.
      dialogs.dismiss(
        (d) => d.kind === "authPrompt" && d.request.request_id === payload.request_id,
        (d) => d.kind === "authPrompt" && d.resolve(null),
      );
      return;
    }
    const answers = await dialogs.authPrompt(payload);
    await authPromptApi.respond(payload.request_id, answers).catch(() => false);
  });
}
