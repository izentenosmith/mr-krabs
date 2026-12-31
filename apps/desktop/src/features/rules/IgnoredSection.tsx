import { useMemo, useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api, ApiError } from "@mr-krabs/api-client";

import { CutText } from "@/components/CutText";
import { focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { ignoredQuery, useRuleData } from "./queries";
import { useRowFocus, WindowList } from "./RowList";
import { EmptyLine, SectionCard } from "./SectionCard";
import { useActionError } from "./useActionError";

/** pages/reglas.md "Sugerencias ignoradas". */
export function IgnoredSection() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const ignored = useQuery(ignoredQuery);
  const data = useRuleData();
  const ids = useMemo(() => ignored.data?.map((s) => s.id) ?? [], [ignored.data]);
  const { lists, focusRow } = useRowFocus();
  const focusAfter = useFocusAfterRefetch(ids, ignored.dataUpdatedAt, focusRow);
  const actionError = useActionError();
  const restoring = useRef(false);

  const restore = async (id: string, button: HTMLElement) => {
    if (restoring.current) return; // one at a time (MASTER §7.3 R5)
    restoring.current = true;
    focusAfter.opened(button);
    try {
      await api.suggestion.restore(id).catch((raw: unknown) => {
        if (ApiError.from(raw).code !== "NOT_FOUND") throw raw; // already restored
      });
      focusAfter.arm(id, focusPageTitle);
      await qc.invalidateQueries({ queryKey: ignoredQuery.queryKey });
    } catch (raw) {
      actionError(raw);
    } finally {
      restoring.current = false;
    }
  };

  return (
    <SectionCard focusTitle queries={[ignored, ...data.queries]}>
      {() =>
        !ignored.data?.length ? (
          <EmptyLine>{t("rules.ignored.empty")}</EmptyLine>
        ) : (
          <>
            <p className="text-muted-foreground p-2 text-xs">{t("rules.ignored.hint")}</p>
            <WindowList items={ignored.data} rowHeight={49} lists={lists} aria-label={t("rules.sections.ignored")}>
              {(s) => {
                const category = data.names.category(s.categoryId).name;
                return (
                  <div className="flex items-center gap-3 p-2 text-sm">
                    <CutText className="min-w-0 flex-1">{t("rules.ignored.item", { category, text: s.text })}</CutText>
                    <Button
                      variant="outline"
                      size="sm"
                      data-row-focus={s.id}
                      aria-label={t("rules.ignored.allowName", { category, text: s.text })}
                      onClick={(e) => void restore(s.id, e.currentTarget)}
                    >
                      {t("rules.ignored.allow")}
                    </Button>
                  </div>
                );
              }}
            </WindowList>
          </>
        )
      }
    </SectionCard>
  );
}
