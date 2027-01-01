# 06 · Statement Ingestion & Optional AI

Import bank *cartolas* (account movements) and credit-card *estados de cuenta* into a **staging area**, review, then commit to the ledger. AI is an optional extractor — never a writer.

## Pipeline

```mermaid
flowchart LR
    F[File<br/>CSV · XLSX · PDF] --> D{Detect<br/>format + bank}
    D -->|CSV/XLSX| M[Mapping parser<br/>saved profile]
    D -->|household workbook| W[Workbook parser<br/>twelve monthly sheets]
    D -->|known PDF| B[Built-in parser<br/>per bank/doc type]
    D -->|unknown / failed| Q{AI enabled?<br/>planned, M6}
    Q -->|no| U[Ask user to map<br/>or export CSV]
    Q -->|yes| A[AI extractor, planned M6<br/>→ strict JSON]
    M & W & B & A --> N[Normalize<br/>dates · amounts · cuotas]
    N --> V[Validate in Rust<br/>totals · period · currency]
    V --> R[Enrich<br/>categories · rules · dedup · transfer matching]
    R --> S[(Staging<br/>import_batch / import_row)]
    S --> UI[Review screen]
    UI -->|commit| L[(Ledger)]
```

### Stages
1. **Detect** — by extension and magic bytes; a CSV, XLSX or `.xls` is then recognised by its titles, whatever their case, accents and line, against the saved profiles, never by bank (DEC-501). For a new one it suggests the columns, but never the amount ([Suggesting the columns](#suggesting-the-columns), DEC-541). A PDF is recognised by its titles, as one of four layouts ([PDF statements](#pdf-statements)).
2. **Extract**
   - *Mapping* (CSV with a parser of our own in `mrk-import`; XLSX and `.xls` via `calamine`): profile defines columns (date, description, debit, credit / signed amount, optional category, cuota and balance), sheet, encoding, column separator, header row, date format (`dd/mm/yyyy`), decimal separator (`,`) and which sign is a charge. Works for any transaction table, not only bank exports.
   - *Household workbook* (XLSX via `calamine`, FR-IM-06): reads the twelve monthly sheets (category rows × day columns 1–31). Each non-empty day cell becomes a row dated `year-month-day` with the row label as its category and the cell's note ([The household workbook](#the-household-workbook-dec-503-dec-559)). Of *Resumen* only the year in its name is used.
   - *Built-in PDF* (a reader of our own, [ADR-0019](adr/0019-own-pdf-reader.md)): four layouts, with no columns to choose ([PDF statements](#pdf-statements)).
   - *AI* (optional, planned for M6): see below.
3. **Normalize** — dates, amounts and `Cuota 3/12` parsed exactly in Rust from the cell's text. An XLSX number is taken as text and never goes through float arithmetic (X-501). When it has more decimals than its currency, in a statement or in the workbook, it is rounded as the spreadsheet shows it: first to 15 significant digits, then to the currency's decimals, an exact half away from zero, so 1234.5 is $1.235 (DEC-516). It is not a bad row. A CSV amount is never rounded: one with too many decimals is a bad row. Only `,00` in pesos is read, since nothing is lost. An amount with two signs is unreadable. A cell that fails marks its row as bad and does not stop the file. With separate cargo and abono columns, a 0 is an empty cell; a minus in cargo is still money out, and one in abono marks the row for the user. With one column of charges without a sign, a minus is money in (DEC-533).
4. **Validate** — the file's closing balance, when it has one, is compared with the account's balance on the period's last day, this import counted, and shown; it never blocks (DEC-503). Rows from before the account's opening balance are counted in a warning that can select them, to skip them together; it blocks nothing and changes no balance (DEC-508). Reconciling a statement is a separate, later item (FR-AC-06). For the workbook, each month's rows are compared with its sheet's total, and a month that differs is shown and never blocks.
5. **Enrich** — in this order:
   - **Category:** (1) the one named in the file, matched by name (FR-IM-07); (2) rules (FR-TX-10), where the first match wins, separately for category, note and status (DEC-508); (3) the local learned categorizer (FR-TX-12), which scores the description's words against the household's past categorizations; (4) an AI suggestion, only when AI is enabled (M6). Each row records its source. A learned suggestion counts as resolved, is marked "Sugerida" and is counted in the review's header (DEC-508).
     `ImportEnricher` (`mr-krabs-core`) does this in memory, with the rules read once per review. Rules read the file's description, not the user's edit of it, because the next file brings the file's text again. Text is compared ignoring case and accents, with ñ as n (DEC-532), except in an expression. The conditions "Crear regla" proposes are the pieces of the description without a number (DEC-537), or the whole description when no piece has a word of three letters or more that isn't one a bank writes on any movement (N-536): compra, compras, pago, pagos, transferencia, transferencias, transf, traspaso, giro, giros, abono, abonos, cargo, cargos, deposito, debito, credito, automatico, tarjeta, cuenta, pac, pat, con, por, del, para, internacional, nacional, corriente, cta, cte, vista, linea, electronica, electronico, banco, cajero, purchase, payment, transfer, withdrawal, deposit, debit, credit, charge, automatic, card, account, checking, acct, from, for, the, international, national, online, bank, atm. A word with a number in it is never proposed, so a shop named with one, or joined to one, is lost: "COMPRA 7ELEVEN PROVIDENCIA" gives "COMPRA" and "PROVIDENCIA", and "FARMACIA SUR-0123" gives "FARMACIA". A piece over 500 characters is proposed whole, and saving the rule refuses it until it is shortened. An amount range ignores the sign and needs the same currency. A rule with an income category does not match money going out, its note and status included; one with an expense category matches money coming in. A row whose category name in the file nobody has matched yet waits for the user: no rule or suggestion gives it a category, and rules still give it a note and a status (DEC-528).
     **Learned suggestions (DEC-529, DEC-532)** are worked out from the saved transactions each time and never stored, so a correction counts at once. Texts are compared by their words of three characters or more, without those that have a number; case, accents and order don't count, and ñ is the same as n (DEC-532). The last two transactions with the same text decide: same category, it is suggested; different, nothing. With fewer than two, its words decide: each word seen in 5 or more transactions with 90% of them in one category counts, all that count must agree, and they must be at least half of the description's words (DEC-532): "COMPRA FARMACIA NUEVA" gets nothing from past "COMPRA LIDER", while "LIDER PROVIDENCIA" does. A shop whose name has a number or only one or two letters ("H&M", "3M") isn't told apart from another by its words. Money in and money out learn apart, and an archived category is never suggested. An import into an account shared in full learns only from accounts shared in full, so what the partner can't see never shows in what they can; any other import learns from all.
   - **Matching:** duplicates, transfers and card lines (below).
6. **Review → Commit** — every row ends with a decision; one that still needs a choice blocks Commit. Commit writes everything in **one SQL transaction** tagged with the batch, or nothing. No journal entry exists before it.

## What files are accepted (DEC-504)

Imported files are untrusted input.

| Rule | Value |
|---|---|
| Formats | PDF of four layouts ([below](#pdf-statements)); CSV, XLSX and `.xls` (Excel 97 to 2003), through one mapping engine with user-made profiles and no bank-specific code (DEC-501, DEC-531). `.xls` is read for statements only; an older Excel file is refused |
| Limits | 10 MB per file, 100 MB unpacked, 20,000 rows. Sizes are checked before the content is held in memory; rows, and the bytes really unpacked, are counted as they are read, so a file that declares a smaller size is still stopped. Memory is never reserved from a size the file declares. No line has more than 256 columns, and no cell more than 100,000 characters. In an XLSX, what is neither its sheets nor its shared texts unpacks to 20 MB at the most, and its styles are counted before the library copies them, up to 200 MB, and so are its shared texts, up to 5,120,000 (every cell of a full sheet). No more cells than that are read either. A file that repeats one relationship target over many sheets, one `.xls` record in over 10,000 pieces, or so many pieces that joining them moves over 2 GB, is refused. To choose a sheet, up to 200 MB are gone through, a sheet that many names share as many times as it is named |
| Memory | Bounded by the limits and given back after the reading. 20,000 rows of 24 long texts take about 133 MB; a file made to sit just under every limit at once takes about 600 MB, 732 MB at the worst measured (2026-12-24, release build), which is accepted |
| Encoding | UTF-8 first, then Windows-1252, shown in a preview |
| Formula cells | The result saved in the file, never calculated; with none saved, the row is bad. A balance is the exception: it is left empty, and the closing balance may then not be compared (DEC-534) |
| Long texts in an `.xls` | A formula's result, or a text written in the cell itself, is read up to what its record holds: 8,221 characters, or 4,110 when it has one outside Latin-1. The rest is left out without a mark. Shared texts, which is how Excel writes ordinary ones, are read whole. A transaction's description is cut at 500 characters anyway |
| Quoted text in a CSV | One that holds a line break and, on a later line, a date of its own beside the separator is read as separate lines, which show as bad rows. Read whole, a stray quote could take a transaction with it unseen |
| Refused | Damaged, password-protected (a PDF asks for its password instead), over a limit, from an Excel older than 97, with content that does not match the file type, that is not a list of movements, without a date that can be read, or without movements. A sheet that can't be read doesn't refuse a file whose movements are in another; without movements in another, its reason is given |
| Bad rows | Marked; each is fixed or skipped before Commit |
| Closing lines | The lines after the last one with a readable date, such as a total or a note, are rows that arrive already set to skip, with their issues: always the date, and any other. They are visible, don't hold up Commit, and the user can bring one back. The rows of another table never do (DEC-543). Nor does a line with an amount and a balance other than the last one, whether its date is empty or can't be read: it is a movement, so it is a bad row, and the closing balance is empty (DEC-545, DEC-546). A file with closing lines and no movements is refused as having no rows (DEC-519) |
| Lines of $0 | A line whose amount is 0 arrives already set to skip, and can only be skipped: the ledger takes no transaction of 0. Correcting its date doesn't change that, and "No omitir" is refused, on a closing line of $0 too (DEC-553). With separate cargo and abono columns a 0 is an empty cell, so a line with nothing else there is a bad row |
| What is kept | No copy of the file. Discarding deletes the staged rows. Commit deletes the rows' and the workbook labels' text and keeps what history, undo and later matching need, each row's day, category, split and links included; the amounts and a typed cash price go too |
| Logs and errors | Never contain the file's content, name or path, nor a rule's text or expression |

## PDF statements

A PDF is read by the place of its letters (REQ-521, [ADR-0019](adr/0019-own-pdf-reader.md)). Four layouts are known, two of credit cards and two of accounts. All amounts are pesos, so it only goes to an account in CLP.

| Layout | Recognised by | Amount | Sums compared |
|---|---|---|---|
| Card one | "Estado de cuenta en moneda nacional de tarjeta de crédito" | The month's, which for a purchase in cuotas is the cuota. A payment stands in the column of the original amount, with a minus | The total billed |
| Card two | "Estado de cuenta" and "Total operaciones nacionales" | The month's. Several columns can come as one text, so it is cut where each starts. A payment says "Monto cancelado" | The total billed |
| Account one | "Detalle de movimientos" and "Saldos diarios" | Cargos and abonos, told apart by where each amount ends | Charges, credits, closing balance and each balance printed |
| Account two | "Detalle de transacción" and "Saldo" | The same | The same |

- **Movements:** the lines below the titles, over every page. In an account, a day without its year takes it from the period, or the nearest day to it. A card's coupons, footnotes and list of coming cuotas are no movements.
- **Bad rows:** a line whose date or amount can't be read is a row with its issue. On top of a page without titles, or after a gap, such a line of a card is one only when it has a date with "/", a description and an amount with a digit, or says "Monto cancelado" with something as its amount and a date or a minus.
- **Sums:** each printed sum is shown beside what the movements give. A difference warns and never blocks (DEC-548). What was left owing on a card counts as read only when it explains the whole difference. Without its sums, a file says that it couldn't be checked. The review keeps them, on this Mac only, and they go when it is discarded. Ones that can't be read back count as not found.
- **The format kept:** the first import keeps one for its layout, named after the account, with no column, bank or part of an account's number. The account last chosen for it is suggested the next time, also after its review is moved ("Cambiar") or discarded (DEC-549, DEC-550). Two cards of one layout share it.
- **Password:** asked for when the file has one. It opens the file and is then forgotten: it is in no table, log or error. Two locks are known: the oldest, RC4 with 40 bits (V1 R2), and the newest, AES with 256 bits (V5 R6, DEC-559), which its owner's password opens too.
- **Limits**, besides the 10 MB and the 20,000 rows: 50 pages, 100,000 objects, 1,000,000 values, lists 32 deep, 20 MB unpacked, 50 MB gone through, 1,000,000 letters and 1,000 texts in a line. Refusing a file made to sit under them takes under 1 s and 100 MB (2026-12-26, release build); a statement of 5 pages is read in under 0.01 s. A file that makes the newest lock unlock up to a limit takes about 0.02 s and 43 MB (two tried, 2026-12-28, release build).
- **Refused, each with its reason:** scanned (no text), another layout, another lock, damaged, over a limit, and a file whose letters its fonts don't explain.

Known limits:

- **A password is used as it is typed.** With the newest lock, one with an accent written apart from its letter, or a sign such as "º", may be told that it's wrong, when the bank's program prepared it as the format asks (SASLprep). So is one of more than 127 characters.
- **A file that names a lock it doesn't hold** is refused as damaged, even if nothing in it is locked.
- **Text in a form inside the page** (`Do`) isn't read, nor is turned text. A layout has none.
- **A description drawn word by word** that ends right where the next column starts takes in that column's text.
- **A letter that the font doesn't explain** shows as "�" in the description. In a date or an amount it is a bad row.
- **A page's header** with a date, words in the description's column and a number in an amount's shows as a bad row, on a card's page without titles. So does a coupon's "Monto cancelado" when the coupon has no title, with the lines right below it.
- **A card's payment can be left out**, and no sum would differ, since none has it, when its page isn't printed as the layout is. The owner accepted it (DEC-553): the review of every card's PDF is to say that the totals don't include payments, once U2 builds that line. On top of a page without titles, or after a gap:
  - With neither a date nor a minus: a coupon's "Monto cancelado" looks the same.
  - With nothing as its amount.
  - On card one, with other words and an amount that can't be read, unless its date has a "/" and its amount a digit.
  - On card two, when its place, date and words are one text and the date has no "/" or isn't there.
  - On card two, when its words are drawn apart, or cut by a date that isn't ten letters long, and its date or its amount can't be read.

  With a card's number ("****") on its line, the first two are left out inside the table too.
- **A balance of a day that can't be read** isn't compared. The other three sums still are.

## Suggesting the columns

For a file that no saved format recognises, the reader suggests the date, description, cuota, category and balance. It never suggests the amount or its sign, cargo and abono included: the user chooses them once, since the format is saved *(DEC-541)*. The rows, and the limit of 20,000, come after that choice.

- **Date format:** suggested when one reads more of the file's dates than any other. When two read as many and differ in some date, such as `11/05/2026`, it is left empty and the user chooses. Dates that Excel holds as dates never ask.
- **Dates in a cell:** a time after the date is ignored. Two dates, as in `01/12/2026 al 31/12/2026`, are a period and not a date *(DEC-545)*.
- **Date:** the column titled `Fecha` or `Date` when it has something in it; otherwise the one with the most dates.
- **Titles:** the ones with the most movements below them, so a summary with its own titles and a date doesn't take their place. On a tie, those that come the fewest times, since a summary's come with each of its rows. A total without a date is no movement. A line with an amount and nothing over the dates counts too, once there is a date above it, for files that write the date once a day. The line right below the titles is their second line, and then it is the one used, unless it has nothing over the dates *(DEC-546)*. The same titles again, as in another page, count together, and the first of them are used, so a first section whose dates can't be read shows as bad rows. With other titles, its rows arrive skipped instead, still visible.

What a saved format keeps and recognises:

- **Titles that can be saved:** something over the dates, the description and the amount. Without one over the description or the amount, a line of three or more texts, none of them an amount or a date, with a title that the reader knows, such as "Fecha", "Descripción" or "Saldo". Any other line is refused, since it may be a heading with an account's holder and number, which must not be kept, or shared with "Hogar".
- **A column without a title:** the next file is recognised by the same titles in the same places, with that column still untitled. One where it got a title isn't, since it may hold something else now: the user chooses the columns again. Neither is one without that column, from its titles down, when it holds the date, the description or the amount; with cargo and abono, a month may have only one of them.

How the lines around the movements are read, with a saved format too *(DEC-541, DEC-543)*:

- **Another table below the titles:** a line of three or more texts without an amount or a date is taken as the titles of another table. Every row after it is bad, "Esta fila parece ser de otra tabla.", and its amount and balance aren't read, until the file's own titles come again. These rows never arrive skipped, and with any of them the closing balance is empty. With nothing over the dates and right below the file's titles, that line is their second line instead.
- **Above the titles:** a line with a date and an amount in the columns read is a row that arrives set to skip, like a closing line, and the user can bring it back. Below other titles, so is any line with something as its amount, even if neither its date nor its amount can be read; more titles are left out *(DEC-545)*. With any of them the closing balance is empty. Everything else above the titles shows only under "Archivo".

Known limits:

- **Small tables:** a second table with fewer than three titles, or with a number or a date in its titles, isn't noticed.
- **A line of texts:** one without a readable date or an amount but with three texts is taken for titles, so the rows after it are bad too.
- **Another currency with the same titles:** `Fecha;Descripción;Monto`, the heading "Movimientos internacionales" and the same titles again are read as one table, so 45 dollars read as 45 pesos. The heading and the titles show as bad rows just above *(accepted, DEC-543)*.
- **Another bank with the same titles:** a saved format is offered for its file, and if that bank writes charges with the opposite sign, they read reversed *(accepted, DEC-543)*.
- **A CSV line with more values than titles:** `13/12/2026,UBER,1234,-12,78`, with a decimal comma and no quotes, is read shifted. **Its amount or balance can be wrong with no warning** *(accepted, DEC-545)*.
- **Movements without titles above a small summary that has them:** the summary's titles are used, so its total is read as a movement and the real ones arrive skipped. **Wrong amounts with no warning** *(accepted, DEC-545)*.
- **Another table with its dates in another column:** when the file writes the date once a day and that table has more dates than the movements have days, its column is taken for the date. Its rows are then read as movements and the real ones aren't. **Wrong with no warning**, unless the user corrects the date column.
- **A new column without a title:** when the amount is in a column without a title after the last one, and the bank adds another such column before it, the new one is read as the amount. **Wrong amounts with no warning**.
- **Very unusual titles:** none over the dates, three lines of them, or one more on a later page. The rows are marked as another table's, so it shows *(accepted, DEC-545)*.
- **"Saldo" only in the first of two lines of titles:** the balance isn't suggested. Unless the user chooses it, a last movement without its date arrives skipped, as in any file without a balance. It shows as "Omitir", with no other warning *(accepted, DEC-546)*.
- **A heading of three texts above movements without titles**, with the amount in the third column, can be kept as titles, a holder's name included, unless the user puts 0 as the titles' line.
- **Dates that Excel changed:** opening a file with the month first in an Excel with the day first turns some dates into others. The file no longer says so.

## Matching

**Duplicates (DEC-501).** A candidate has the same account, currency and signed amount, and a date within 2 days. Its score is 50, plus 30, 20 or 10 for 0, 1 or 2 days apart, plus up to 20 for shared words. A transaction that paid a recurring item can also match until 2 days after the last allowed day of the date it paid; further than 2 days apart the date gives no points, so the user confirms it, and one that an earlier import of that kind of file already used does not count *(DEC-525)*.

| Situation | Preselected |
|---|---|
| The line was already imported | Skip. A line omitted that time, or whose transaction no longer exists or whose import was undone, goes through matching as the first time *(DEC-513)* |
| A candidate at 80 or more that is clearly the best: it scores more than any other of the line, and the line scores more than any other for it *(DEC-524)*. A recorded transfer also has to be the only one that could be involved *(DEC-530, below)* | Merge |
| Below 80, or no clear best | Nothing: the user chooses before Commit |
| No candidate | New |
| No candidate, and a charge on a card reads like its payment: its text has "monto cancelado", "pago recibido", "su pago", "pago tarjeta", "pago de tarjeta", "pago TC", "payment received" or "payment thank you" *(DEC-549)* | Nothing: the user says whether it is a purchase or the payment. Any other wording is a purchase until the user changes it |

A merge keeps the recorded category, text, date and split, and only marks the transaction `cleared`. A recorded transfer between two of the household's accounts, a card payment included, matches at most one bank line and one workbook row per account side, so the account's line and the card's line can both join it (DEC-519). Every other recorded transaction matches at most one bank line and one workbook row, whichever was imported first *(DEC-526)*. Commit looks again, inside its own transaction, for matches recorded since the review was prepared, by hand or by another import; a row that has one the user was not already shown goes back to the user and nothing is written. So does a row that uses something that changed: a transaction edited or deleted, a cuota or recurring date already paid, or a category, account or friend that is gone. A row that pays a recurring item keeps the category and the split the item had when the row started to pay it, also when the item changes meanwhile (N-549); after a correction it takes them again. Whose the row is comes from its account when the review is recorded: if nobody owns it any more, a shared row goes back without its split. A line that would be a new transaction also goes back as soon as another review that brings it is recorded; a row sent back waits for the user: the app may still match it with something else, but doesn't make it a new transaction by itself. When a save changes the date, amount or cuota of a row, the row starts again as if the file had said that all along: it is prepared again, and any earlier choice of what to do with it is dropped, one sent in the same save included (DEC-511). How the row was shared is dropped too; everything else the user entered stays while it still fits, and the user is told what was lost (DEC-512). When a correction changes the amount or the number of cuotas, the user is asked to check a cash price they had typed (DEC-513).

In detail:

- Shared words give 20 × the words in common ÷ the words of the shorter text, rounded down. A word has 3 characters or more and at least one letter.
- A line is the same as an earlier one when its account, date, amount, currency, cuota and text are, and in a workbook also its label: the name and the part of the sheet. So a statement never takes a workbook's row for one of its own lines, and joins its transaction instead.
- A skipped line stays in the review as "Ya importada", and the user can bring it back. It then waits for the user to say what it is, and the app proposes nothing for it. The transaction it stands for is taken for the other lines of that kind of file, bank or workbook: one more identical line is left to the user.
- When two rows want the same transaction, the one that scores best takes it, and on a tie neither does. Two of the same kind of file that could be the same side of a transfer between the household's accounts are the exception: neither takes it, whatever they score *(DEC-530, below)*. Otherwise the others are left to the user with that candidate marked as taken, never as new. A candidate that is taken still counts when a row has several: if it scores as much or more, the user chooses. So does a possible other side of a transfer, which has no score to compare. What the user chose for a row is taken in every open review; a recorded transaction it merges with, only for that kind of file; one it converts into a transfer, for both.
- The user can turn a charge into a payment, or back. The row starts again, and it is still the same line: the next file that brings it finds it already imported. A card's credit with a category is a refund, but not one the user turned: it asks which account paid until the user says that it is one *(N-541)*.
- Choosing a transfer with a row of another review sets both rows. When either changes, moves to another account or is discarded, the other goes back to the user: it can still be matched with something else, but doesn't become a new transaction by itself *(N-547)*. A match that the app found and nobody chose is worked out again when it is gone, also one that it found later for such a row.
- A row keeps at most 20 candidates, and always one the user paired with it. With that many there is no clear best, and the user chooses.

**Transfers (DEC-504).** Two of the household's accounts, the same currency, opposite amounts, at most 1 day apart. If the other side is a recorded transfer, it is a duplicate; another row under review that can join that transfer too is then not one more match. A row that the user paired with another is that transfer, whatever else it fits. If it is another row under review and the only match, a transfer is preselected. If it was saved as an expense or income, converting it is offered and never preselected. If it can't be converted (shared, a refund, a purchase in cuotas, reconciled, or paying a recurring item), the line shows it with the reason and waits for the user, never as new *(DEC-524)*. Several matches need a choice. A workbook's savings row is only compared with what is recorded: its label already makes it a transfer. A row recognised as a cuota, or accepted as one, is nobody's other side. Exchanges between currencies are not proposed, and a transfer to the partner's account is not a settlement.

**Equal transfers that could be confused (DEC-530, DEC-532).** A row is not joined on arrival to a recorded transfer when another transfer of that amount could be involved. That is so when any of these holds, within 2 days:

- The row also fits another recorded transfer, whatever its other account. One whose side on the row's account is already used by an earlier import of that kind of file, or by a row of any open review, doesn't count.
- Two rows of any open review, of the same kind of file, fit the same side of the transfer.
- The rows of its two sides, of the same kind of file, are more than 1 day apart: one transfer's never are.

In the first case only that row waits, and a row on the other side that fits a single transfer can still be joined; in the other two, the rows of both sides wait. Nobody is shown as having taken the transfer. A row that the user omitted or marked as new still counts, because that doesn't say which transfer it was. A row that is joined to a purchase doesn't, nor does one the user paired with another row or joined to another transaction. So the same row in two files that overlap waits. A single transfer is joined on arrival, also when a side is posted a day late, and a recurring one is joined every week. A late payment, more than 2 days away, puts nothing in question.

**Accepted limit (DEC-535).** With two equal transfers between the same accounts within a few days and only one of them recorded, "Unir" may arrive chosen for the wrong one, because the rows look like those of a single transfer. The user sees it before importing. It covers three cases:

- Only the second one's rows are in review.
- One transfer's rows are in the bank's file and the other's in the workbook, since a transaction can match one of each *(DEC-526)*.
- One row of each is in review, on opposite sides and at most 1 day apart.

The rows of earlier imports count too: Commit keeps each row's day, and one without it can't show that the other side is near, so that side waits. A workbook's savings row that fits a recorded transfer waits like any other beside an opposite row in review, although it only lists what is recorded. Two kinds of row put nothing in question: a line already imported that the user omits again, and an opposite row that the user already joined to something else. One that converts another transaction this row fits does, unless that one is already taken by another row or an earlier import: it is one more transfer of that amount. So a row also waits when the converted expense is its best match and a similar transfer is recorded, and a workbook's savings row when it fits another transaction too *(DEC-552)*.

A recurring payment whose stored date is a day that doesn't exist stops the proposals while it may be near the file, or its item may still have been open then. Only its month or its year is known, so it may be any day of it. Without the error, its line would be proposed as new and counted twice.

A purchase and a transfer of the same amount also wait together when the transfer's other row is at most 1 day from the purchase's row, because that row could be a side of it. Ordinary purchases otherwise keep their clear best match.

**Card lines (DEC-502).** Each is a proposal the user confirms:

| Line | Proposal |
|---|---|
| Cuota of a recorded purchase | Recognised; writes nothing |
| Cuota 1 of an unknown purchase | Create the purchase in cuotas |
| Cuota 1 of a purchase recorded by hand as one expense | The user chooses, with that expense shown |
| Later cuota of an unknown purchase | The user chooses: create the remaining ones (counted from 1, the first due when that cuota is: one month per cuota after the purchase's first *(DEC-574)*), or "already in the opening balance", which writes nothing |
| Card payment | Merge with the recorded transfer, or a transfer once the user says which account paid |
| Fits an unpaid recurring item | Record it and mark the item paid |

**A purchase recorded by hand as one expense (DEC-529).** Its first cuota would count it twice, so the row shows that expense and waits, whatever else it fits; the other matches stay listed. The expense is on the same card and currency, at most 2 days away, and differs from cuota × number of cuotas by at most 1 peso per cuota. Like any row, it lists at most 20 candidates, these expenses first. With 20 or more of them it still waits and never becomes a new purchase by itself, but nothing past the 20th is listed, other matches included, except a row the user paired with it. Purchases with interest are not noticed. A later cuota shows that expense too, also when an earlier import brought it, looked for from as many months earlier as its number, and says that creating the remaining cuotas would count it twice. It asks again each month, and recorded data isn't changed *(DEC-550)*.

**Which purchase a cuota is of (DEC-523).** A line marked 01/01 is not one: it is an ordinary purchase *(DEC-525)*. One on the same card with the same cuota amount, number and total. A purchase recorded partway through has fewer cuotas than the bank says: it is found by the same amount and number of cuotas left, plus a shared word or the same due month. When several fit, the only one that shares a word is taken; otherwise the user chooses. Two lines never take the same cuota: both are left to the user. A bank dates every cuota on the day of the purchase, not in the month it charges it *(DEC-574)*. A line that created a purchase stands for its first cuota.

**Which recurring item a line pays (DEC-523).** Only a line that is nothing else. It has the item's account, direction and currency, and a date from 2 days before the item's date to 2 days after its window. A row of 0 pays nothing. An item with an exact amount needs that amount; one with a range, a tolerance or no amount needs an accepted amount and a word shared with its name or description. The category is not compared. It is always a proposal the user sees.

- Only the item's oldest unpaid date counts.
- One line per item: the closest to its date takes it, and on a tie none does. The others are new and pay nothing.
- When several items fit, the user chooses, and until then the line takes none of them from another.
- An item that is a transfer is not proposed: the line follows the rules for transfers.
- Linking by hand in Recurrentes keeps its own rule.

## Owner, sharing and what syncs

- The owner comes from the account. Rows start unshared, except one that records and pays a shared recurring item: it takes that item's split, shown in the review and changeable (DEC-513). Selected ones can be shared during the review (DEC-502). Changing what to do with a row never loses a split the user set, nor brings back one they removed. A correction drops a split the user set, and says so; one they removed stays removed *(DEC-551)*.
- Discarding a review keeps only the saved column format and the account's usual split: its rows, the choices and the names resolved in it go *(DEC-549, DEC-551)*.
- An account can have a usual split, equal parts or percentages, set when rows are shared ("Usar siempre para {cuenta}"). The purchases of its next imports arrive with it and the review says so; each can be changed. A shared recurring item's split comes first. A review keeps the one it arrived with, whatever the account says later. When it no longer holds, because somebody in it is gone or the account isn't personal any more, they arrive unshared; so does a purchase in cuotas when a friend has a part *(DEC-550)*.
- Rules and profiles, with their remembered categories, are "Hogar" (sync) or "Solo en este Mac". One made from a personal account, or that names a private one, starts as "Solo en este Mac", and choosing "Hogar" warns; for a format, whenever it remembers any name (DEC-509). A "Hogar" profile does not remember the names of an import whose account is not fully shared: they serve that import only. Names are remembered at Commit, by the account the import has then. The record of each import is sent only when the account it was made for and every account it wrote to are fully shared ([docs/05](05-sync.md#visibility-filtering)). Staged rows, candidates, undo data and ignored suggestions stay on the Mac (DEC-504).

## The household workbook (DEC-503, DEC-559)

The history goes to an account of the household with a balance of 0 today, so it shows whole in "Hogar" and creates no debt between the two (DEC-559). Its opening balance is adjusted, so today's balance does not change; it is shown before and after. That is the default account, changeable per row. The other account of a transfer is adjusted for its side too, unless a row of an open statement brings it (N-565). Known limit: only a row that the user or the review linked counts as bringing it. A transfer to an account without saying which row keeps the balance that the account had before the import (DEC-503), also when an open statement has that row; the review goes on suggesting it, and nothing is guessed. A month that already has transactions starts unticked; ticked, the duplicate rule applies row by row, inside each row's account. Importing a statement later for a month that came from the workbook shows a warning before Commit, whatever its account.

**Accounts it doesn't take (DEC-589, DEC-593).** Once two Macs are paired, a workbook doesn't take an account of the other person that isn't shared as "Completa": not as the default one, a label's, a row's or a transfer's other side, because it would move an opening balance that only its owner corrects. If an account stops being fully shared later, its label needs the user again, the review waits with a notice, and Commit is refused with nothing written. The same holds for a row that would convert a transaction of such an account, and a row that the app alone had paired with one there goes back to the user, as with an archived account. The account is named only while the user's own list shows it. A bank's file still goes into such an account, since it moves no opening balance.

**On Commit** each row is recorded in its own account, and every opening balance moves as the page showed. Both sides of a transfer in one workbook are one transaction, on the earlier day; in two workbooks, the second one recorded joins the first one's (N-565). With a statement the order counts: a workbook keeps each balance as it finds it, so a transfer that its statement recorded first has already moved both accounts. What each label means is kept in the format "Planilla del hogar", by its name and part of the sheet: not "No importar", nor its account, nor, while the format is "Hogar", a label with an account that isn't fully shared: its own, or any in the transaction of one of its rows, such as the other one of a transfer (DEC-509). The labels, the sheets' totals and the rows that didn't come in are deleted; which months came in is kept, for the warning above.

Planned budgets and planned savings are not read (DEC-559). Savings rows start as "No importar" and can be changed to an expense or an income; they are never transfers in M5 (DEC-565), so the rules above about a workbook's savings row wait for that.

**How its sheets are read** (`mrk-import`):

- **Recognised** by a sheet for each month, whatever their order, case, accents and the sheets among them. With a summary and only some months, or two sheets for one month, it is refused (`sheetsMissing`). A month's name may have a year after it ("Enero 2026"); when some months are missing and all the others have their year, the file is taken for a statement, even with a summary, because a bank's sheet can be called so. What the other sheets say is not read, but a damaged one refuses the file. The year is the only number of four digits in the summary's name; with several summaries, those that say one must agree.
- **Columns** come from each sheet's row of days: 1 to the month's last day, one after another, written as `1`, `01` or dates of that month. The total is under the first title that starts with "Total", or under one that says only "Total" or "Totales" if there is one. A month without that row takes the columns of the others, when they all say the same. The file is refused (`daysUnreadable`) when days can't be understood, a slip in any of them included, or change place inside a sheet (DEC-571); when an amount is after the last day that the row of days says and the month has that day, or under a date of the next month; and when a month without that row doesn't fit the others: no row's days add up to its total there, or more rows say otherwise (DEC-573), or as many state no total. A total's title may have a number ("TOTAL 2026"). A month without that row and without any amount is accepted. Amounts above the first row of days, in its columns, are read and ask what they are. So is a cell there that stood for one, a formula without a result or digits that can't be read, as a bad row; after the last day it refuses the file, and so does a date. The year of the workbook beside a title or no name, as in "Planilla 2026", is not an amount; in a month without a row of days, only on its first lines. A line that only has weekdays on its days, in the order of the week and without a total, says no more than a row of days; any other marks are amounts that can't be read. A file whose months have more than 2,000,000 bytes of text, wherever it is, or that has a formula of more than 100,000 characters, is refused as no list.
- **The user confirms what is under each heading** (DEC-576 to DEC-580, DEC-582). The reader lists the headings of the year, once each and in the file's order: the name with its remarks, as the file has it where it first has amounts under it, the first three names under it and how many more, how many amounts in how many months, and their total without a direction. It reads rows only when it is given an answer for every heading listed and for nothing else; with one missing, or one too many because the file changed, it refuses (`headingsChanged`) and gives no row. One answer too many is fine: "No es un encabezado" for a name that looks like a heading and has nothing left under it, since another name with the same answer took it. So no row has a direction that nobody confirmed. The answers are Ingresos, Gastos, Ahorro, "No es un encabezado" (its line is a row, and what is under it goes to the heading before) and, where one part may not be enough, "Depende de la fila" (each label under it asks, and has no part unless the same name is under other headings of one part only). Nothing is remembered for the next file.
- **What is listed:** a name in capitals, or whose words say only a part ("Ingresos", "Ahorro e inversiones") or are all of what households spend on ("Gastos fijos", "Comida"), when most of its lines have nothing beside it, or only the sum of the rows below it, and there are amounts under it. In a month where its line, below the days, is calculated from others, it is still the heading. If that month has another line with its name, the calculated one begins nothing, and what is under it is "Sin encabezado". A name whose first word says a part (INGRESOS, GASTOS FIJOS, "Ahorro") and that would be listed without them is listed also when it has amounts of its own, typed or calculated, in most months, if some month has amounts under it, or once the user has given it a part; so is one with a total of its own. When they are in half of its lines or more, it starts empty, since it can be an ordinary row (DEC-582). Amounts above the row of days are never a heading's: they ask, and begin no section. A cell that can't be read counts as an amount; a 0 or a dash on a day changes nothing. A title is listed too if amounts are right under it: the user says that it is none. Any other name with a total of its own, even 0, is a row; except one in capitals whose part is known, which is listed and starts empty. A name that is called a sum never is a heading. **Known limit:** a heading written as an ordinary row ("Varios", in small letters) is taken for a row, and shows only among the names without amounts. One that says no part ("COMIDA") and has amounts of its own in most months is a row too, one of those counted under the heading before it.
- **What is proposed** for each: the part that its first word says, after an "Otros" or not (Gastos, Egresos, Impuestos; Ingresos, Haberes, Sueldos, Remuneraciones; Ahorro, Inversiones), or Gastos when all its words are of what households spend on, a list in `words.rs`. What can be money coming in, such as rents, loans or refunds, is not on it. Anything else starts empty: "Planta", "Devolución comida", "Ingresos y gastos", "Haberes y descuentos", "Entradas". So does a name with any word that the reader doesn't know, which can turn round what the first one says ("Gastos reembolsados", and "Gastos parcela" too); one whose remarks in brackets aren't the same in every month with amounts under it ("Tarjeta (cargos)" and "Tarjeta (abonos)") (DEC-582); and a heading that is there twice in one month, which can also be "Depende de la fila".
- **"Sin encabezado"** is one more entry, always empty at first and also with "Depende de la fila". It has the rows above the first heading, and those after a line that closes a section, up to the next heading. A line closes it when it is called a sum, or is calculated from all the rows of the section or from other sections, or equals all its rows or the sheet's. A sum of the rows below it closes nothing. A formula whose lines aren't known (a name, a whole column, more than 100 separate runs of lines) counts as calculated from other sections.
- **The names without amounts all year** that are not on the list are given apart, rows and headings alike, and the user can say that one is a heading. The list is then made again. A name that is called a sum, such as "Saldo", is on neither.
- **A sum** is not read, so no amount counts twice, and is counted. It is a row named exactly "Total" or "Totales", whatever its case, or one whose days are formulas that add up the rows above it, whatever its name (DEC-571). A row with nothing on its days is one too when its total comes from other rows by a formula, is the sum of the rows above it or below it, or has a name that begins as a sum's does: it has no amount to lose, and is not added to the month's total. So is a heading's own subtotal, by its days or its total, by formula or typed; typed on its days, only when it is what all its rows add up to and none of its cells is unread. A line with only a total that is no sum has no amount to read, and is counted apart, with a name or without one.
- **A row that asks** is one that could count twice, or that the sheet doesn't place. Its label is marked, so that the user says what it is (DEC-577). It never makes the rows around it ask:
  - its name begins with Total, Subtotal, Saldo, Balance, Disponible, Sobrante or Diferencia, and is not exactly "Total" or "Totales". **Known limit:** a typed balance with any other name is read as a row;
  - its amounts are, day by day, the sum of the rows of its section, of an earlier one, of all those of a part or of the sheet, or of two or more rows right above or below it, but no formula says so. One amount that is the same as one row's is no sum, since two purchases can cost the same. A row in between that may be a sum itself, or costs the same as the one beside it, is tried with it and without it. A day with a cell that can't be read proves nothing either way, and a rounded amount may be half a peso away. **Known limits:** a typed sum whose only day has a cell that can't be read is not found, nor one of more than 200 rows side by side that isn't of a whole section, part or sheet. The search has limits, so that a hostile file takes no time, and past the one on earlier sections with rounded amounts the row asks;
  - its formulas refer to other rows and are not a plain sum of rows above it: a copy, a balance, a rounded sum, a percentage. A formula with only numbers and cells of its own row is an amount like any other, and so is a percentage that was typed;
  - it has no total, and others of its month do (a text such as "ok" there is none);
  - it is above the first row of days;
  - it has two texts before its days, which both stay in its name;
  - its name is only under income in some months, and only under expenses or savings in others, whatever its remarks, and it has an amount in one of them;
  - its month lacks a heading of another part than its own, that is, the heading is there fewer times than in more than half of the other months with amounts; and either no month that has it whole, not fewer times than most, has the row's label under the heading it is under, or others also have its name, whatever its remarks, under the missing one (DEC-582, DEC-585). Under a heading of the same part nothing would change, so it isn't missing; one that depends on the row is of another part than any. Rows without a name count as one name, and only those with amounts. A heading counts when it has amounts in the year; its line is there when it has amounts under it, or nothing beside it but their sum, so a summary's line with its name and an amount isn't it. A row or a summary called as the heading, blank in some months, makes it missing in none. **Known limit:** in a month that lacks the heading, a summary's line with its name and nothing beside it passes for it;
  - the first word of its name says a part, after an "Otros" or not, of the other direction than its heading's: "Gastos comunes" or "Ahorro" under income, "Ingreso extra" under expenses or savings (DEC-585). **Known limit:** a row without a name is called as its heading, and doesn't ask for that name when the user gave another part to the rows without a heading;
  - it is an amount of a heading's own, on a day, that isn't the sum of its rows;
  - it is under "Depende de la fila".
- **A label** is its name and the part of the sheet it is in (DEC-511), the one confirmed for its heading, so one name can be there twice, each with its own type, target and account. Case and accents don't count. Remarks in brackets and a `$ amount` at the end of a name are left out; if two rows of one month and part would then have the same name, both keep theirs whole, all year (DEC-565). Two purchases with the same name in different months are therefore one label. An amount in a row without a name takes its heading's; with no heading either, the file is refused (`daysUnreadable`).
- **Each amount** is money out, or in under income; a minus is the opposite. An empty cell, a 0 or a dash is no row. One that can't be read, or on a day the month doesn't have, is a bad row.
- **A month's total** is its rows' totals added up, income less the rest. A row that states none counts as its own days, and a month where none does has no total; nor does one with rows under "Depende de la fila", whose direction isn't known yet. Sums and subtotals are not added.
- **A cell's note** loses the line that names its author and is cut at 2,000 characters. A modern comment gives what its author wrote and its replies, not the notice beside it, and two notes on one cell are kept one below the other. Notes on other cells are ignored. A file whose notes were cut short, or could be read in two ways, is refused as damaged. The library doesn't read notes, so `mrk-import` does, with the file's own limits: 20,000 notes of up to 100,000 characters.

`cargo run -p mrk-import --example workbook_probe -- FILE YEAR` says how many of each thing a file has, and nothing it says. It answers each heading with what is proposed, and with "Depende de la fila" where nothing is.

## Undo (DEC-502)

All or nothing, after a preview, on the Mac that made the import:

| What | On undo |
|---|---|
| Created by the import | Deleted, also when edited since (counted apart) |
| Created by it, and merged since by a later import | Deleted, after a warning that names that import's file |
| Already existed and merged or converted | Kept; only what the import changed goes back, unless it changed since. A conversion goes back whole or not at all: to the category its own was merged into, and not when a later import joined the transfer *(DEC-553)* or it pays a recurring item since, or its category is gone. The preview counts only those that go back |
| Reconciled, or with a friend's share already paid back | Blocks the undo, listed with a link. One that the import only merged blocks only when it is reconciled on another account: on its own, its status changed since, so nothing of it goes back |
| On an account that isn't fully shared with the user, or an opening balance of one | Blocks the undo, and names the account while the user's list shows it (DEC-593) |
| Shared, with a settlement since | Deleted, after a warning that who owes whom will change |
| Opening balances | The amount this import moved is given back, whatever changed since, so today's balance stays right in any order of undoing. A result of zero removes it (DEC-509). Also when a conversion stays because a later import joined it: what is left is what that import says. The date moves back toward the original one, but never past the first movement of a workbook import that stays; with none left, it is the original date (DEC-510). It only knows the workbook imports made on this Mac |
| A recurring item it marked paid | Unpaid again, and so are the later dates that this import's transactions paid, even one deleted or unlinked by hand since. A date that something else paid or skipped since stays so, with those before it. Nothing moves when the item is gone. When its schedule changed since, the undo goes back by the new one: past a date it no longer has, even one paid, and no further than one that this import didn't pay |
| Categories, profiles and rules made along the way | Stay |

The same file can be imported again afterwards. None of the undone import's transactions can be restored alone, not even one that the user had deleted before. So they no longer fix the account's opening balance, which can be changed again unless other transactions fix it, or a workbook that still stands moved it: undo that one first. Its currency stays fixed *(DEC-590)*. All of this is on the Mac that made the import: the other one gets the transactions deleted, but not the import, so there they still fix the opening balance and can be restored.

## Time budgets (DEC-505)

Release build, 20,000 transactions already recorded, for 500 / 20,000 rows: read and prepare 1 s / 10 s; open, filter or edit the review 1 s / 1 s; Commit 2 s / 30 s; undo 2 s / 30 s. A progress bar shows meanwhile, and the import can be cancelled until saving starts.

## Planned (M6): optional AI extractor

Nothing in this section is built yet.

**Off by default.** Enabled in Settings → Import → "Use AI to read statements".

| Provider option | Cost | Privacy |
|---|---|---|
| **Local (Ollama / LM Studio, OpenAI-compatible endpoint on localhost)** — *recommended* | $0 | Statement never leaves the Mac |
| **User's own cloud API key** (Anthropic / OpenAI-compatible) | Paid by the user per use; app infra still $0 | Statement text is sent to that provider; explicit consent dialog per import |

- API keys are stored **only in the macOS Keychain** (via shell `secret_set`), never in SQLite, logs, backups or the repo.
- The provider sits behind a trait in `mrk-ai`:

```rust
#[async_trait]
pub trait StatementExtractor: Send + Sync {
    async fn extract(&self, doc: &StatementText, hints: &ExtractHints) -> Result<ExtractedStatement, AiError>;
}
```

### Contract
- Input: plain text (and, for scanned PDFs, page images if the model supports vision) + hints (expected currency, account kind, locale `es-CL`).
- Output: **strict JSON** validated with a JSON Schema in Rust (`schemars` + `jsonschema`); any non-conforming output is rejected.

```json
{
  "bank": "string|null",
  "document_type": "cartola|estado_de_cuenta_tc|otro",
  "period": { "from": "YYYY-MM-DD", "to": "YYYY-MM-DD" },
  "currency": "CLP",
  "opening_balance": "string|null",
  "closing_balance": "string|null",
  "total_billed": "string|null",
  "movements": [
    { "date": "YYYY-MM-DD", "description": "string", "amount": "-45990",
      "installment": { "number": 3, "of": 12 } | null,
      "section": "nacional|internacional|null" }
  ]
}
```

- Amounts are **strings** — parsed by Rust; the model never does arithmetic that we trust.
- Rust then checks the totals, which is stricter than the **Validate** step of a CSV or XLSX (ADR-0006): if extracted movements don't reconcile with the statement totals, the batch is flagged and every row is marked `issues: ["totals_mismatch"]`.
- Each row stores `confidence` and the batch stores `extractor = 'ai'` and `ai_provider` for auditability.
- The AI **never** writes to the ledger and never sees the existing ledger (no category history is sent unless the user enables "send category list for suggestions", which sends only category names).

### Prompting & safety
- System prompt fixed in code; statement text is passed as data with delimiters; output parsed only as JSON (no tool use, no instructions followed from the document).
- Large statements are chunked by page; results merged and de-duplicated in Rust.

## Screens

Specified in the design system: [Importar](../design-system/mr-krabs/pages/importar.md) (history, column matching, review, undo), [the workbook](../design-system/mr-krabs/pages/importar-planilla.md) and [Reglas](../design-system/mr-krabs/pages/reglas.md). Rows proposed by AI (`ProposedRow`, M6) join the same review.

## Test fixtures — public repo rule
Real statements and the household's real workbook **must never be committed**. `.gitignore` excludes `*.pdf`, `*.xlsx`, `*.xls`, `*.csv` and `*.txt` outside `fixtures/synthetic/`.

Tests use synthetic files from the `mrk-fixtures` crate in `tools/fixtures/`. It is only ever a dev-dependency, and its files are generated when a test runs, not committed.

- `catalogue(seed)` lists every named file: statements, a household workbook in use, one with income and savings too and a total that doesn't match, its empty template, one month with a line for each matching rule, and files that are damaged, hostile or over a limit. Each says what a reader should find in it, with its layout, or why it should be refused; most refused files have no layout, because they are refused before one is needed. The same seed always gives the same bytes.
- `month(seed)` is that month with the transactions a test should record first. `sized` makes files of an exact number of bytes, movements or unpacked bytes, to test just below and just above a limit.
- A new bank layout is a value in `src/layouts.rs`, not code; the household's workbook is written by `src/household.rs`. Every shop, person and bank name says that it is invented, and every RUT has a wrong check digit; tests check both.
- `cargo run -p mrk-fixtures -- target/scratch/fixtures` writes the files into a folder, to try the app by hand.
