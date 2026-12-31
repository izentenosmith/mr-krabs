import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";

/** A page card as Resumen's: bordered, no shadow (MASTER §4), headed by an h3. */
export function Section({
  title,
  aside,
  busy,
  children,
  label,
  ref,
}: {
  title: ReactNode;
  aside?: ReactNode;
  busy?: boolean;
  children: ReactNode;
  /** The region's accessible name. */
  label: string;
  ref?: Ref<HTMLElement>;
}) {
  return (
    <section ref={ref} aria-label={label} aria-busy={busy || undefined} className="bg-card flex min-w-0 flex-col gap-3 rounded-lg border p-4">
      <h2 className="text-base font-semibold">
        {title}
        {aside && (
          <>
            {" "}
            <span className="text-muted-foreground text-sm font-normal">{aside}</span>
          </>
        )}
      </h2>
      {children}
    </section>
  );
}

/** MASTER §7.2 loading line. */
export function Loading() {
  const { t } = useTranslation();
  return (
    <p aria-busy className="text-muted-foreground text-sm">
      {t("shell.loading")}
    </p>
  );
}
