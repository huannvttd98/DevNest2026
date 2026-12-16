import { describe, expect, it } from "vitest";
import { cellTone, parseOutput, rowTone, toTsv } from "./report";
import type { ExecOutput } from "./api";

const out = (p: Partial<ExecOutput>): ExecOutput => ({
  exit_code: 0,
  signal: null,
  stdout: "",
  stderr: "",
  truncated: false,
  ...p,
});

describe("parseOutput", () => {
  it("splits rows and notes", () => {
    const r = parseOutput(
      out({ stdout: "web1|nginx|a.com|/var/www/a/public|Laravel|CHƯA CHẶN|-\r\n@note|hello\nplain line\n\n" }),
      true,
    );
    expect(r.ok).toBe(true);
    expect(r.rows).toEqual([["web1", "nginx", "a.com", "/var/www/a/public", "Laravel", "CHƯA CHẶN", "-"]]);
    expect(r.notes).toEqual(["hello", "plain line"]);
  });

  it("keeps everything as notes when the script has no columns", () => {
    expect(parseOutput(out({ stdout: "a|b\n" }), false)).toMatchObject({ rows: [], notes: ["a|b"] });
  });

  it("explains failures", () => {
    expect(parseOutput(out({ exit_code: 1, stderr: "sudo: a password is required\n" }), true).error).toMatch(
      /passwordless sudo/,
    );
    expect(parseOutput(out({ exit_code: 2, stderr: "x\ny\nz\n" }), true).error).toBe("y · z");
    expect(parseOutput(out({ exit_code: 5 }), true).error).toBe("Exit code 5");
  });
});

describe("tones", () => {
  it("classifies audit wording", () => {
    expect(cellTone("CHƯA CHẶN")).toBe("danger");
    expect(cellTone("THỰC THI ĐƯỢC (200)")).toBe("danger");
    expect(cellTone("ĐÃ CHẶN")).toBe("ok");
    expect(cellTone("bị chặn (404)")).toBe("ok");
    expect(cellTone("KHÔNG RÕ")).toBe("warn");
    expect(cellTone("Laravel")).toBeNull();
    expect(rowTone(["x", "ĐÃ CHẶN", "THỰC THI ĐƯỢC (200)"])).toBe("danger");
    expect(cellTone("LỘ SOURCE: .php khác trả về dạng text")).toBe("danger");
    expect(cellTone("KHÔNG CÓ FILE PHP")).toBeNull();
    expect(cellTone("thiếu curl – không test được")).toBe("warn");
    expect(cellTone("bị chặn (403) – qua localhost, xem tay")).toBe("warn");
  });

  it("classifies fix wording", () => {
    expect(cellTone("ĐÃ ÁP DỤNG (configtest OK, đã reload)")).toBe("ok");
    expect(cellTone("ĐÃ CHẶN (kiểm tra các file PHP khác)")).toBe("ok");
    expect(cellTone("CẦN XEM: các file PHP khác sẽ bị chặn")).toBe("warn");
    expect(cellTone("XEM TRƯỚC – chưa thay đổi gì")).toBe("warn");
    expect(cellTone("ĐÃ BỎ CHẶN")).toBe("warn");
    expect(cellTone("LỖI: configtest thất bại, đã hoàn tác")).toBe("danger");
  });
});

describe("toTsv", () => {
  it("joins with tabs and strips separators from values", () => {
    expect(toTsv(["A", "B"], [["1", "x\ty"]])).toBe("A\tB\n1\tx y");
  });
});
