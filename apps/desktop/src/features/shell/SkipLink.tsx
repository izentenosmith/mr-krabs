import { useTranslation } from "react-i18next";

import { buttonVariants } from "@/components/ui/button";
import { focusPageTitle } from "@/lib/page-focus";
import { cn } from "@/lib/utils";

/** MASTER §5: the first stop of the Tab key, seen only while focused; it passes over the sidebar to the page's title. */
export function SkipLink() {
  const { t } = useTranslation();
  return (
    <a
      href="#main"
      onClick={(e) => {
        e.preventDefault(); // the address's hash holds the route
        focusPageTitle();
      }}
      className={cn(buttonVariants({ variant: "outline" }), "fixed top-2 left-2 z-50 not-focus:sr-only")}
    >
      {t("shell.skipToContent")}
    </a>
  );
}
