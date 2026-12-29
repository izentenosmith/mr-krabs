import type { PercentDto } from "@mr-krabs/api-client";

/** A `PercentDto` whose English text follows from its es-CL one: `"12,5 %"` → `"12.5%"`. No thousands. */
export const percent = (bp: number, esCL: string): PercentDto => ({
  bp,
  display: { "es-CL": esCL, en: esCL.replace(/\s%$/, "%").replace(",", ".") },
});
