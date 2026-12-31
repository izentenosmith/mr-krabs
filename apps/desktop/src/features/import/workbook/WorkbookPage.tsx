import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { PageTitle } from "@/components/PageTitle";

import { importQuery } from "../queries";
import { workbookQuery } from "./queries";

/** `/import/{batchId}/workbook`: what each row of the household workbook is, before its review (pages/importar-planilla.md). */
export function WorkbookPage({ batchId }: { batchId: string }) {
  const { t } = useTranslation();
  const book = useQuery(workbookQuery(batchId));
  const kept = useQuery(importQuery(batchId));
  const batch = book.data?.batch ?? kept.data;
  return (
    <section className="flex flex-col gap-4">
      <PageTitle takeLostFocus>{t("import.workbook.pageTitle", { year: batch?.year ?? "" })}</PageTitle>
      {batch && <p className="text-muted-foreground text-sm break-words">{batch.fileName}</p>}
    </section>
  );
}
