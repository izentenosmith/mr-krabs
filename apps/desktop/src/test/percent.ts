import type { PercentDto } from "@mr-krabs/api-client";

/** A `PercentDto` as Rust sends it, both texts from the es-CL one: `"12,5 %"` → `"12.5%"`. */
export const percent = (bp: number, esCL: string): PercentDto => ({
  bp,
  display: { "es-CL": esCL, en: esCL.replace(/\s%$/, "%").replace(",", ".") },
});
