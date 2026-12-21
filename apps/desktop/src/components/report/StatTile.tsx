import type { ReactNode } from "react";

/** A stat tile (Resumen's tiles, the card page's): a caption over its value and lines. */
export function StatTile({ caption, children }: { caption: string; children: ReactNode }) {
  return (
    <div className="bg-card flex flex-col gap-1 rounded-lg border p-4">
      <p className="text-muted-foreground text-xs">{caption}</p>
      {children}
    </div>
  );
}

/** The tile's value: MASTER §3 hero figure. */
export const heroFigure = "text-[28px] leading-9 font-semibold tabular-nums whitespace-nowrap";
