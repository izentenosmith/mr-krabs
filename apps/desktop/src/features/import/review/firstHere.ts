/** The first of `ids` that is among `rows`. Both can be 20,000 long, so it looks at each row once. */
export function firstHere<Row extends { id: string }>(ids: readonly string[], rows: readonly Row[]): Row | undefined {
  const byId = new Map(rows.map((r) => [r.id, r]));
  const id = ids.find((one) => byId.has(one));
  return id === undefined ? undefined : byId.get(id);
}
