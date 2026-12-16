import { describe, expect, it } from "vitest";
import { promptLabel } from "./authPrompts";

describe("promptLabel", () => {
  it("drops the (user@host) prefix and the trailing colon", () => {
    expect(promptLabel("(root@203.0.113.5) Verification code: ")).toBe("Verification code");
    expect(promptLabel("Password: ")).toBe("Password");
    expect(promptLabel("Passcode or option (1-3):")).toBe("Passcode or option (1-3)");
  });

  it("never returns an empty label", () => {
    expect(promptLabel("")).toBe("Answer");
    expect(promptLabel(" : ")).toBe("Answer");
  });
});
