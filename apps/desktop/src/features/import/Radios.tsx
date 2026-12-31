import { useId } from "react";

import { FieldError } from "@/components/form/Field";

/** Each value with its label. */
export type Options<T extends string> = readonly (readonly [T, string])[];

/** A labelled group of native radios; refused, its first one takes focus. */
export function Radios<T extends string>({
  label,
  isLabelHidden,
  error,
  value,
  options,
  onChange,
}: {
  label: string;
  isLabelHidden?: boolean;
  error?: string;
  value: T | null;
  options: Options<T>;
  onChange: (value: T) => void;
}) {
  const id = useId();
  return (
    <div data-field className="flex flex-col gap-1.5">
      <p id={id} className={isLabelHidden ? "sr-only" : "text-sm font-medium"}>
        {label}
      </p>
      <div id={`${id}-group`} role="radiogroup" aria-labelledby={id} aria-describedby={error && `${id}-error`} className="flex flex-wrap gap-x-4 gap-y-1">
        {options.map(([option, text], i) => (
          <label key={option} className="flex items-center gap-2 text-sm">
            <input
              type="radio"
              name={id}
              value={option}
              checked={value === option}
              onChange={() => onChange(option)}
              data-refused={error && i === 0 ? "" : undefined}
              className="accent-primary"
            />
            {text}
          </label>
        ))}
      </div>
      {error && <FieldError key={error} id={`${id}-error`} controlId={`${id}-group`}>{error}</FieldError>}
    </div>
  );
}
