import { describe, expect, it } from "vitest";
import { splitArgs } from "./args";

describe("splitArgs", () => {
  it("splits on whitespace", () => {
    expect(splitArgs("  a  b\tc ")).toEqual(["a", "b", "c"]);
    expect(splitArgs("")).toEqual([]);
  });

  it("supports quotes and escapes", () => {
    expect(splitArgs(`"/var/www/my site" 'it''s' a\\ b ""`)).toEqual(["/var/www/my site", "its", "a b", ""]);
    expect(splitArgs(`"say \\"hi\\""`)).toEqual(['say "hi"']);
    expect(splitArgs(`'no \\escape'`)).toEqual(["no \\escape"]);
  });

  it("rejects unterminated quotes", () => {
    expect(() => splitArgs(`"open`)).toThrow(/Unterminated/);
  });
});
