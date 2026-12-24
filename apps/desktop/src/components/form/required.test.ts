import { filled, REQUIRED, requiredText } from "./required";

describe("required text (N1)", () => {
  it("whitespace is empty; anything else is filled", () => {
    expect([filled(""), filled("  \t"), filled(" a ")]).toEqual([false, false, true]);
  });

  it("the schema rejects empty text with the shared required key", () => {
    const result = requiredText().safeParse("   ");
    expect(result.success).toBe(false);
    expect(result.error?.issues[0]?.message).toBe(REQUIRED);
    expect(requiredText().safeParse("Casa").success).toBe(true);
  });
});
