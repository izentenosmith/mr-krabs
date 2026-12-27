import type { ReactNode } from "react";
import { TriangleAlert } from "lucide-react";

/** Under Alcance, always on the page so it is announced when it comes. It never blocks (DEC-509). */
export function ScopeWarning({ children }: { children: ReactNode }) {
  return (
    <div role="status" className="text-warning flex items-start gap-1.5 text-xs">
      {children && (
        <>
          <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          <p>{children}</p>
        </>
      )}
    </div>
  );
}
