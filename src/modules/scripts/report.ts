import type { ExecOutput } from "./api";

/** Parsed output of one server in "Run on servers". */
export interface ServerReport {
  /** `|`-separated data rows (only when the script declares columns). */
  rows: string[][];
  /** `@note|…` lines and any other non-row output. */
  notes: string[];
  ok: boolean;
  /** Short reason when `ok` is false. */
  error?: string;
}

export function parseOutput(out: ExecOutput, hasColumns: boolean): ServerReport {
  const rows: string[][] = [];
  const notes: string[] = [];
  for (const raw of out.stdout.split(/\r?\n/)) {
    const line = raw.trimEnd();
    if (!line.trim()) continue;
    if (line.startsWith("@note|")) notes.push(line.slice(6));
    else if (hasColumns && line.includes("|")) rows.push(line.split("|"));
    else notes.push(line);
  }
  if (out.truncated) notes.push("(output truncated)");

  const ok = out.exit_code === 0;
  return { rows, notes, ok, error: ok ? undefined : failureReason(out) };
}

function failureReason(out: ExecOutput): string {
  const stderr = out.stderr.trim();
  if (/sudo: (a password is required|a terminal is required)/i.test(stderr)) {
    return "sudo needs a password on this server (only passwordless sudo works here)";
  }
  if (/sudo: .*not found|sudo: command not found/i.test(stderr)) return "sudo is not installed";
  const last = stderr.split(/\r?\n/).filter(Boolean).slice(-2).join(" · ");
  if (out.signal) return `Killed by signal ${out.signal}${last ? `: ${last}` : ""}`;
  return last || `Exit code ${out.exit_code ?? "unknown"}`;
}

export type Tone = "danger" | "warn" | "ok";

/** Colour hint for a result cell (PHP execution audit wording). */
export function cellTone(value: string): Tone | null {
  const v = value.toUpperCase();
  if (/CHƯA CHẶN|THỰC THI ĐƯỢC|LỘ SOURCE/.test(v)) return "danger";
  if (/ĐÃ CHẶN|BỊ CHẶN/.test(v)) return "ok";
  if (/KHÔNG RÕ|REDIRECT|KHÔNG KẾT NỐI|KHÔNG GHI/.test(v)) return "warn";
  return null;
}

export function rowTone(row: string[]): Tone | null {
  const tones = row.map(cellTone);
  if (tones.includes("danger")) return "danger";
  if (tones.includes("warn")) return "warn";
  if (tones.includes("ok")) return "ok";
  return null;
}

/** Tab-separated text (pastes cleanly into Excel / Google Sheets). */
export function toTsv(header: string[], rows: string[][]): string {
  const clean = (v: string) => v.replace(/[\t\r\n]+/g, " ");
  return [header, ...rows].map((r) => r.map(clean).join("\t")).join("\n");
}
