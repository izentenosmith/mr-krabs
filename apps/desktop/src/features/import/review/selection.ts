import type { ImportFilter, ImportRowSelection } from "@mr-krabs/api-client";

/** Rows ticked one by one, or a whole filter less some, loaded or not. */
export type Selection = { type: "ids"; ids: ReadonlySet<string> } | { type: "filter"; except: ReadonlySet<string> };

export const NOTHING: Selection = { type: "ids", ids: new Set() };
export const EVERYTHING: Selection = { type: "filter", except: new Set() };

export const isSelected = (s: Selection, id: string) => (s.type === "ids" ? s.ids.has(id) : !s.except.has(id));

/** `total`: how many rows the filter has. */
export const countSelected = (s: Selection, total: number) => (s.type === "ids" ? s.ids.size : Math.max(0, total - s.except.size));

export function toggle(s: Selection, id: string): Selection {
  const next = new Set(s.type === "ids" ? s.ids : s.except);
  if (!next.delete(id)) next.add(id);
  return s.type === "ids" ? { type: "ids", ids: next } : { type: "filter", except: next };
}

export const without = (s: Selection, gone: readonly string[]): Selection =>
  s.type === "ids" && gone.some((id) => s.ids.has(id)) ? { type: "ids", ids: new Set([...s.ids].filter((id) => !gone.includes(id))) } : s;

export const sent = (s: Selection, filter: ImportFilter): ImportRowSelection =>
  s.type === "ids" ? { type: "ids", ids: [...s.ids] } : { type: "filter", filter, exceptIds: [...s.except] };
