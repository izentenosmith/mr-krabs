import { useLayoutEffect, useRef, type ComponentProps } from "react";

import { cn } from "@/lib/utils";

import { controlClass } from "./Field";

/**
 * A date field (MASTER §7.1). Empty, its text is `muted-foreground`: WebKit writes today's date there
 * (Design/DEC-1071). The mark is set on the element, for a field the form doesn't render again as it changes.
 */
export function DateInput({ ref, className, onChange, ...props }: Omit<ComponentProps<"input">, "type">) {
  const own = useRef<HTMLInputElement | null>(null);
  const mark = () => {
    own.current?.toggleAttribute("data-empty", own.current.value === "");
  };
  // Every render: a form can also fill the field.
  useLayoutEffect(mark);
  return (
    <input
      {...props}
      type="date"
      ref={(node) => {
        own.current = node;
        if (typeof ref === "function") ref(node);
        else if (ref) ref.current = node;
      }}
      onChange={(e) => {
        mark();
        onChange?.(e);
      }}
      className={cn(controlClass, "data-empty:text-muted-foreground", className)}
    />
  );
}
