import type { CategoryOption } from "./TxDialog";

/** Options in order, consecutive ones of the same root inside one `<optgroup>`. */
export function CategoryOptionList({ options }: { options: CategoryOption[] }) {
  const runs: Array<{ group?: string; key: string; items: CategoryOption[] }> = [];
  for (const o of options) {
    const last = runs.at(-1);
    const key = o.groupId ?? o.group ?? "";
    if (last && o.group && last.key === key) last.items.push(o);
    else runs.push({ group: o.group, key, items: [o] });
  }
  const opts = (items: CategoryOption[]) =>
    items.map((c) => (
      <option key={c.id} value={c.id}>
        {c.name}
      </option>
    ));
  return runs.map((run, i) =>
    run.group ? (
      <optgroup key={`${run.key}-${i}`} label={run.group}>
        {opts(run.items)}
      </optgroup>
    ) : (
      opts(run.items)
    ),
  );
}
