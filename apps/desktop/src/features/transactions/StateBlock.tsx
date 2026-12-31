import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import { cn } from "@/lib/utils";

/** Empty / not-yet-available block in place of a view's content (MASTER §7.2). */
export function StateBlock({
  icon: Icon,
  title,
  body,
  children,
  className,
}: {
  icon: LucideIcon;
  title: string;
  body?: string;
  children?: ReactNode;
  /** `border-0` inside a card, which has its own. */
  className?: string;
}) {
  return (
    <div className={cn("text-muted-foreground flex flex-col items-center justify-center gap-2 rounded-lg border p-8 text-center", className)}>
      <Icon aria-hidden className="size-6" />
      <p className="text-base font-semibold">{title}</p>
      {body && <p className="text-sm">{body}</p>}
      {children}
    </div>
  );
}
