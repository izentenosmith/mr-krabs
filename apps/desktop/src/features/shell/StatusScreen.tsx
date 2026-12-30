import type { ReactNode } from "react";

/**
 * Full-window holder for app-level states (loading, not yet available, start-up error). What it says is
 * the `main` content; while `busy` there is none yet.
 */
export function StatusScreen({ children, busy }: { children: ReactNode; busy?: boolean }) {
  const Holder = busy ? "div" : "main";
  return (
    <Holder aria-busy={busy || undefined} className="bg-background flex min-h-screen items-center justify-center p-8">
      <div className="max-w-md">{children}</div>
    </Holder>
  );
}
