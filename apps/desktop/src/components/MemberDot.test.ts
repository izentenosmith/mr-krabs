import { describe, expect, it } from "vitest";

import { memberInitials } from "./MemberDot";

describe("memberInitials (F30)", () => {
  it("takes a whole grapheme: a decomposed accent or a joined emoji stays whole", () => {
    const initials = memberInitials([
      { id: "a", displayName: "E\u0301mile Prueba" },
      { id: "b", displayName: "👩‍👩‍👧 Casa" },
    ]);
    expect(initials.get("a")).toBe("E\u0301");
    expect(initials.get("b")).toBe("👩‍👩‍👧");
  });

  it("two members with the same first grapheme take two each", () => {
    const initials = memberInitials([
      { id: "a", displayName: "E\u0301mile" },
      { id: "b", displayName: "E\u0301va" },
    ]);
    expect(initials.get("a")).toBe("E\u0301M");
    expect(initials.get("b")).toBe("E\u0301V");
  });
});
