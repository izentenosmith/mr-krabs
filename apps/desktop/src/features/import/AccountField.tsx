import { useMemo, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { controlClass, Field } from "@/components/form/Field";
import { groupAccounts } from "@/features/accounts/groups";
import { accountsListQuery } from "@/features/accounts/queries";

import { QueryNote } from "./QueryNote";

/**
 * The accounts a file can be of, those of one `currency` when it is given, and the chosen one while it is still live.
 * A workbook's have to be fully shared with the user; one that no longer is stays while it is the chosen one, so its name shows.
 */
export function useFileAccounts(accountId: string, currency?: string, isWorkbook = false) {
  const accounts = useQuery(accountsListQuery("combined"));
  // "Por cobrar" keeps itself; no file is of it.
  const offered = useMemo(
    () => accounts.data?.filter(({ account }) => account.systemRole === null && (currency === undefined || account.currency === currency) && !(isWorkbook && account.ownerOnly && account.id !== accountId)) ?? [],
    [accounts.data, currency, isWorkbook, accountId],
  );
  return {
    query: accounts,
    offered,
    account: offered.find((a) => a.account.id === accountId)?.account,
    /** Loading, failed or none at all. */
    hasNone: offered.length === 0,
  };
}

export type FileAccounts = ReturnType<typeof useFileAccounts>;

/** "Cuenta" of Asociar columnas and of a PDF, or another `label`; `noneId` names why there is none to choose. */
export function AccountField({
  accounts: { query, offered, account, hasNone },
  noneId,
  primary,
  label,
  error,
  onChange,
}: {
  accounts: FileAccounts;
  noneId: string;
  primary?: RefObject<HTMLButtonElement | null>;
  label?: string;
  error?: string;
  onChange: (accountId: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Field label={label ?? t("import.columns.account")} error={error}>
        <select value={account?.id ?? ""} onChange={(e) => onChange(e.target.value)} className={controlClass}>
          <option value="">{t("import.columns.chooseOne")}</option>
          {groupAccounts(offered).map((g) => (
            <optgroup key={g.id} label={t(`accounts.group.${g.id}`)}>
              {g.accounts.map((a) => (
                <option key={a.account.id} value={a.account.id}>
                  {a.account.name}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
      </Field>
      <QueryNote query={query} id={noneId} primary={primary} />
      {query.data && hasNone && (
        <p id={noneId} className="text-muted-foreground text-xs">
          {t("import.columns.noAccounts")}
        </p>
      )}
    </>
  );
}
