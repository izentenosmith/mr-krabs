/**
 * Catalogue keys whose `en` value may equal its `es-CL` value, each with the reason
 * (DEC-903 Q9). Every other `en` leaf must differ from its `es-CL` leaf; the identity test in
 * `src/acceptance/i1.acceptance.test.ts` fails on a new identical value, and on an entry
 * here that is no longer identical.
 */

const TEMPLATE = "Placeholders and symbols only: no words to translate.";
const PROPER = "Proper name, the same in every language.";
const SAME_WORD = "The English word is spelled the same as the Spanish one.";

export const IDENTICAL_ALLOWED: Readonly<Record<string, string>> = {
  "lens.tooltip": TEMPLATE,
  "members.colors.member_a": SAME_WORD,
  "shell.brand": PROPER,
  "dashboard.noRate": TEMPLATE,
  "calendar.total": SAME_WORD,
  "period.label": TEMPLATE,
  "period.weekdayInitial.6": "Saturday and sábado share the initial S.",
  "period.inText": TEMPLATE,
  "period.shortWithYear": TEMPLATE,
  "period.range": TEMPLATE,
  "backup.fileFilter": PROPER,
  "rates.value": TEMPLATE,
  "rates.sourceManual": SAME_WORD,
  "currencyName.CLF": "UF is the Chilean unit's own abbreviation, used as is in English.",
  "currency.EUR": "ISO code and the currency's name, spelled the same in English.",
  "currency.CLF": "ISO code and the Chilean unit's proper name (Unidad de Fomento).",
  "accounts.scopes.personal": SAME_WORD,
  "accounts.personal": SAME_WORD,
  "accounts.card.notSet": TEMPLATE,
  "accounts.kind.cuenta_vista":
    "A Chilean account product with no exact English name, kept like UF (owner en copy review).",
  "tx.export.filterName": "CSV is a file format's name, the same in every language.",
  "tx.fxAmounts": TEMPLATE,
  "tx.split.total": SAME_WORD,
  "tx.split.totalSeparator": TEMPLATE,
  "tx.split.percentSign": TEMPLATE,
  "tx.member.joined": TEMPLATE,
  "budget.col.total": SAME_WORD,
  "import.workbook.rows.withPart": TEMPLATE,
  "recurring.nameAndKind": TEMPLATE,
  "recurring.accountCategory": TEMPLATE,
  "recurring.transferAccounts": TEMPLATE,
  "recurring.kindAndAccounts": TEMPLATE,
  "recurring.amount.approx": TEMPLATE,
  "recurring.amount.range": TEMPLATE,
  "recurring.freq.window": TEMPLATE,
  "recurring.rules.none": TEMPLATE,
  "recurring.postDialog.weightsSeparator": TEMPLATE,
  "recurring.postDialog.candidate": TEMPLATE,
  "rules.listSeparator": TEMPLATE,
  "rules.sentence.arrow": TEMPLATE,
  "rules.apply.change": TEMPLATE,
  "rules.mappings.namePart": TEMPLATE,
  "settleUp.settlementMarker": TEMPLATE,
  "settleUp.group": TEMPLATE,
  "settleUp.total": SAME_WORD,
};
