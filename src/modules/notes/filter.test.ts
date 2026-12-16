import { describe, expect, it } from "vitest";
import type { Note } from "./api";
import { buildSections, isMultiline, matches, preview } from "./filter";

let seq = 0;
function note(p: Partial<Note>): Note {
  return {
    id: `n${++seq}`,
    kind: "command",
    title: "t",
    content: "c",
    folder: "",
    connection_id: null,
    pinned: false,
    created_at: "",
    updated_at: "",
    ...p,
  };
}

const names: Record<string, string> = { a: "Server A", b: "Server B" };
const opts = {
  query: "",
  kind: "all" as const,
  activeConnectionId: "a",
  connectionName: (id: string) => names[id],
};

describe("matches", () => {
  it("needs every word, anywhere, any case", () => {
    const n = note({ title: "Restart nginx", content: "sudo systemctl restart nginx", folder: "Web" });
    expect(matches(n, "")).toBe(true);
    expect(matches(n, "NGINX restart")).toBe(true);
    expect(matches(n, "web sudo")).toBe(true);
    expect(matches(n, "nginx docker")).toBe(false);
  });
});

describe("buildSections", () => {
  it("orders: this server, pinned, folders, unfiled, other servers", () => {
    const notes = [
      note({ title: "pinned", pinned: true }),
      note({ title: "docker ps", folder: "Docker" }),
      note({ title: "docker logs", folder: "docker" }),
      note({ title: "loose" }),
      note({ title: "on A", connection_id: "a" }),
      note({ title: "on B", connection_id: "b", pinned: true }),
    ];
    const s = buildSections(notes, opts);
    expect(s.map((x) => x.title)).toEqual(["This server · Server A", "Pinned", "Docker", "Other notes", "Other servers"]);
    // Folder names group case-insensitively and keep the first spelling.
    expect(s[2].notes.map((n) => n.title)).toEqual(["docker ps", "docker logs"]);
    expect(s[4].notes.map((n) => n.title)).toEqual(["on B"]);
  });

  it("without an active terminal, linked notes go to other servers", () => {
    const s = buildSections([note({ title: "on A", connection_id: "a" })], { ...opts, activeConnectionId: null });
    expect(s.map((x) => x.key)).toEqual(["others"]);
  });

  it("treats a link to a deleted server as global", () => {
    const s = buildSections([note({ title: "orphan", connection_id: "gone" })], opts);
    expect(s).toEqual([{ key: "unfiled", title: "All notes", notes: [expect.objectContaining({ title: "orphan" })] }]);
  });

  it("filters by kind and query", () => {
    const notes = [note({ title: "ls", kind: "command" }), note({ title: "todo", kind: "text" })];
    expect(buildSections(notes, { ...opts, kind: "text" })[0].notes.map((n) => n.title)).toEqual(["todo"]);
    expect(buildSections(notes, { ...opts, query: "zzz" })).toEqual([]);
  });
});

describe("preview", () => {
  it("shows the first non-empty line and counts the rest", () => {
    expect(preview("\n  cd /srv \n\ndocker compose up -d\n")).toEqual({ line: "cd /srv", more: 1 });
    expect(preview("uptime")).toEqual({ line: "uptime", more: 0 });
    expect(isMultiline("a\nb")).toBe(true);
    expect(isMultiline("a\n")).toBe(false);
  });
});
