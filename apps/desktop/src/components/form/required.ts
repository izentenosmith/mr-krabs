import { z } from "zod";

/** The i18n key every form shows for an empty required field. */
export const REQUIRED = "errors.field.required";

/** Whether a text field holds more than whitespace. */
export const filled = (s: string) => s.trim().length > 0;

/** A required text field: shape only, Rust validates the value (CLAUDE.md rule 5). */
export const requiredText = () => z.string().refine(filled, REQUIRED);
