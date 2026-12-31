import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { DateInput } from "@/components/form/DateInput";
import { controlClass, Field } from "@/components/form/Field";
import { MoneyInput } from "@/components/form/MoneyInput";

import { Group, Option } from "./RadioList";
import type { FormField, Problems, RowForm } from "./rowForm";

const DIRECTIONS = ["charge", "credit"] as const;

/** The cells of a row that couldn't be read, to be written by hand; `children` is its description. */
export function CellFields({
  has,
  form,
  problems,
  currency,
  group,
  onChange,
  children,
}: {
  has: Partial<Record<FormField, true>>;
  form: RowForm;
  problems: Problems;
  currency: string;
  /** The name its radios share. */
  group: string;
  onChange: (patch: Partial<RowForm>) => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <div data-cells className="flex flex-col gap-4">
      {has.date && (
        <Field label={t("import.review.row.date")} error={problems.date}>
          <DateInput value={form.date} onChange={(e) => onChange({ date: e.target.value })} />
        </Field>
      )}
      {has.amount && (
        <div className="flex items-start gap-4">
          <div className="min-w-0 flex-1">
            <Field label={t("import.review.row.amount")} error={problems.amount}>
              <MoneyInput currency={currency} value={form.amount} onChange={(e) => onChange({ amount: e.target.value })} />
            </Field>
          </div>
          <Group label={DIRECTIONS.map((d) => t(`import.review.row.${d}`)).join(" / ")} error={problems.direction}>
            {DIRECTIONS.map((direction) => (
              <Option
                key={direction}
                group={group}
                isChosen={form.direction === direction}
                onChoose={() => onChange({ direction })}
              >
                {t(`import.review.row.${direction}`)}
              </Option>
            ))}
          </Group>
        </div>
      )}
      {has.installment && (
        <Field label={t("import.review.row.installment")} error={problems.installment}>
          <input value={form.installment} onChange={(e) => onChange({ installment: e.target.value })} autoComplete="off" className={controlClass} />
        </Field>
      )}
      {children}
    </div>
  );
}
