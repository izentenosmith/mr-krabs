import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download } from "lucide-react";
import { toast } from "sonner";
import { ApiError, api, type TxQuery } from "@mr-krabs/api-client";

import { LockedButton } from "@/features/recurring/LockedButton";
import { errorCopyKey } from "@/lib/api-errors";

export interface ExportCsvButtonProps {
  /** The list's own query, without paging (M9/DEC-902 Q5): read at click time. */
  query: Omit<TxQuery, "cursor" | "limit">;
  /** Nothing to export: the list is loading, empty, failed with no rows or not available. */
  locked: boolean;
}

/** The last segment of a path: the toast names the file, never its folder. */
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/**
 * "Exportar CSV…" (pages/transactions.md "M9", M9/DEC-913): the native save dialog, then
 * `tx_export_csv` for the list as shown, then a toast. One export at a time (R5); the toast
 * still shows when the answer arrives after the page is gone (R7, toast only).
 */
export function ExportCsvButton({ query, locked }: ExportCsvButtonProps) {
  const { t } = useTranslation();
  const [exporting, setExporting] = useState(false);
  // A ref as well as state: a second click in the same tick must see the first.
  const busy = useRef(false);

  const run = async () => {
    if (locked || busy.current) return;
    busy.current = true;
    try {
      const path = await api.dialog.saveFile({
        defaultPath: t("tx.export.fileName"),
        filters: [{ name: t("tx.export.filterName"), extensions: ["csv"] }],
      });
      if (path === null) return; // cancelled: nothing happens
      setExporting(true);
      const { rows } = await api.tx.exportCsv({ query, path });
      toast.success(t("tx.export.done", { count: rows, file: fileName(path) }));
    } catch (raw) {
      const e = ApiError.from(raw);
      const onPath = e.code === "VALIDATION" && e.fields?.path !== undefined;
      toast.error(onPath ? t("tx.export.unwritable") : t(errorCopyKey(e.code)));
    } finally {
      busy.current = false;
      setExporting(false);
    }
  };

  return (
    <LockedButton variant="outline" locked={locked || exporting} aria-busy={exporting || undefined} onClick={() => void run()}>
      <Download aria-hidden />
      {exporting ? t("tx.export.inFlight") : t("tx.export.button")}
    </LockedButton>
  );
}
