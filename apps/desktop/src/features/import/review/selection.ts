import type { ImportFilter, ImportRowSelection } from "@mr-krabs/api-client";

/** Rows of one filter: ticked one by one, or all of it less some, loaded or not. */
export type Selection = { filter: ImportFilter } & ({ type: "ids"; ids: ReadonlySet<string> } | { type: "filter"; except: ReadonlySet<string> });

export const picked = (filter: ImportFilter, ids: Iterable<string> = []): Selection => ({ type: "ids", filter, ids: new Set(ids) });
export const everything = (filter: ImportFilter): Selection => ({ type: "filter", filter, except: new Set() });

export const isSelected = (s: Selection, id: string) => (s.type === "ids" ? s.ids.has(id) : !s.except.has(id));

/**
 * `total`: how many rows the filter has; `loaded`: those on this side. An unticked row was one of them, so
 * one that isn't any more has left the filter, and its total no longer counts it.
 */
export const countSelected = (s: Selection, total: number, loaded: readonly { id: string }[]) =>
  s.type === "ids" ? s.ids.size : total - loaded.filter((r) => s.except.has(r.id)).length;

export function toggle(s: Selection, id: string): Selection {
  const next = new Set(s.type === "ids" ? s.ids : s.except);
  if (!next.delete(id)) next.add(id);
  return s.type === "ids" ? { ...s, ids: next } : { ...s, except: next };
}

export const without = (s: Selection, gone: readonly string[]): Selection =>
  s.type === "ids" && gone.some((id) => s.ids.has(id)) ? picked(s.filter, [...s.ids].filter((id) => !gone.includes(id))) : s;

/** What is still picked once what was sent is done: what the user ticked meanwhile. */
export function lessSent(now: Selection, done: Selection): Selection {
  if (now.filter !== done.filter) return now;
  if (now.type === "ids") return picked(now.filter, [...now.ids].filter((id) => !isSelected(done, id)));
  if (done.type === "filter") return picked(now.filter, [...done.except].filter((id) => isSelected(now, id)));
  return { ...now, except: new Set([...now.except, ...done.ids]) };
}

/** Whether every row picked is among these. All of a filter needs all its pages. */
export function hasAll(s: Selection, loaded: readonly { id: string }[]) {
  if (s.type === "filter") return false;
  const here = new Set(loaded.map((r) => r.id));
  return [...s.ids].every((id) => here.has(id));
}

export const sent = (s: Selection): ImportRowSelection =>
  s.type === "ids" ? { type: "ids", ids: [...s.ids] } : { type: "filter", filter: s.filter, exceptIds: [...s.except] };
