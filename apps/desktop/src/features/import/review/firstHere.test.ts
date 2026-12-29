import { firstHere } from "./firstHere";

/** Rows that count how often they are looked at. */
function counted(n: number) {
  let reads = 0;
  const rows = Array.from({ length: n }, (_, i) => ({
    get id() {
      reads++;
      return `r-${i}`;
    },
  }));
  return { rows, reads: () => reads };
}

describe("firstHere", () => {
  it("looks at each row once, however long the list of places to return to", () => {
    const { rows, reads } = counted(2_000);
    const order = [...Array.from({ length: 2_000 }, (_, i) => `gone-${i}`), "r-1999"];
    expect(firstHere(order, rows)).toBe(rows[1_999]);
    expect(reads()).toBeLessThanOrEqual(2_001); // one more is the assertion's
  });

  it("takes them in the order asked, and none when all are gone", () => {
    const { rows } = counted(3);
    expect(firstHere(["gone", "r-2", "r-0"], rows)?.id).toBe("r-2");
    expect(firstHere(["gone"], rows)).toBeUndefined();
  });
});
