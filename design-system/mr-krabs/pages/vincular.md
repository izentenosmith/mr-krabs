# Page: Vincular (pairing two Macs and joining a household)

> **Status:** approved, M8/DEC-822 (the plan, M8/DEC-819 to DEC-821), M8/DEC-824, DEC-825, DEC-833, DEC-834, DEC-836, DEC-841 to DEC-843; not built. What pairing does was ruled before:
> ADR-0015, M8/DEC-805 to DEC-813, M8/DEC-823, M7/DEC-706 Q9, M7/DEC-708 Q12.
> Builder: U1 `feat/ui-sync`; its data comes from N2, C1, N4 and C2 ("What the build has to provide", at the end).

Overrides and extends [MASTER.md](../MASTER.md). Two Macs are paired once, with a code shown on one and typed on the other. From then on they sync by themselves
while both are open on the same network. It is not a route: the steps are a `Dialog` opened from Ajustes → Otro Mac (`pages/settings.md`), and on a Mac with no household yet
they are the first-run card (MASTER §5.2).

Words used here: the **first Mac** has the household and shows the code; the **new Mac** types it and joins. {nombre} is always the other member's name, and {yo} the name of the person whose Mac this is; on the new Mac, the member it joins as.

- **Why the first Mac shows the code:** whoever reads it is standing at the Mac that has the data. When both already have the household, the button pressed decides: "Vincular otro Mac…"
  shows a code, "Escribir un código…" or "Volver a vincular…" types it.
- **Lens (M3):** lens-independent.

## The way through

| Step | First Mac | New Mac |
|---|---|---|
| Start | Ajustes → "Vincular otro Mac…" | First run: "Unirme a un hogar". With a household: Ajustes → "Escribir un código…", or "Volver a vincular…" after going back to an earlier copy |
| 1 | **Tu pareja**, only if it isn't in the household yet | **Buscar**: the Macs showing a code |
| 2 | **Lo que cambia aquí**, only if an account is affected | |
| 3 | **El código** | **Escribir el código**, on the same screen as the list |
| 4 | **Falta el otro Mac** | **Confirmar**: join, replace or keep, by what this Mac already has |
| 5 | **Vinculado** | **Primera sincronización**; a Mac that keeps its data (4c) goes straight to **Vinculado** |

Nothing is paired until the new Mac confirms in step 4 and the first Mac answers that it knows. Before that, leaving on either Mac leaves both as they were, except that a partner added in step 1 stays in the household.

## Shared by every step

- `Dialog` (`sm:max-w-md`), by MASTER §7.4: the header has the step's title, the body scrolls, the footer has "Cancelar" (`outline`) and at most one primary at its right.
- Clicking outside doesn't close it (an override of the usual overlay click): it would throw the code away. Esc and "Cancelar" do, and no question is asked, except during the first sync.
- On first run, the same content sits in §5.2's card, without the overlay. Until the code is right, "Volver" stands in the place of "Cancelar"; from "Confirmar" on it is "Cancelar". Both go back to the first-run form.
- **No "X" in the corner** (`showCloseButton={false}`): every way out has a word on it.
- **The code is secret while it lasts** (threats F6 and T11): on either Mac it is only on this screen, never in a toast, a tooltip, a log, an error or the clipboard. It is forgotten when the step or the dialog closes, the text typed in the field included.
- **An answer from the other Mac that doesn't come in 10 seconds** counts as a lost connection, so no button stays locked for longer.
- **Names from the network** are plain text, one line, at most 40 characters, cut as any name (`CutText`), with control characters removed by Rust. They never appear in a toast.

## First Mac

### 1. Tu pareja

Only when the household has one member (DEC-813). The text says why; then, always, its own paragraph in the same `text-sm` says not to add a partner whose own Mac already has this household. "(tú)" beside their name in Ajustes → Hogar there tells it from a Mac that holds a copy of
someone else's data; the app can't tell a restored household from a new one *(M8/DEC-836)*. As the focus opens on Nombre, past both paragraphs, the dialog is described by them (`aria-describedby`), so a screen reader says them first. Then come the fields of "Agregar miembro" (`pages/settings.md`, M3), Nombre and Color, with their rules and errors. The primary is "Agregar y seguir".
The line "Queda en tu hogar aunque no termines de vincular." is under the fields.

### 2. Lo que cambia aquí

Shown before the code (DEC-820), and only when at least one of the partner's accounts will lose something here: it isn't "Completa" and this Mac still has all of it. Rust says which.

```
┌ Lo que cambia en este Mac ─────────────────────────┐
│ Estas cuentas son de Pedro y no están como         │
│ "Completa". Cuando su Mac tenga una cuenta entera, │
│ de este se quita lo que dice aquí:                 │
│                                                    │
│ Cuenta corriente   Sus movimientos; queda el saldo │
│ Ahorro             La cuenta y sus movimientos     │
│                                                    │
│ Pasa cuenta por cuenta, no todas a la vez. Los     │
│ gastos compartidos se quedan, sin decir la cuenta. │
│ Si su Mac no llega a recibir una cuenta, aquí no   │
│ se quita nada de ella.                             │
│                       [Cancelar] [Mostrar código]  │
└────────────────────────────────────────────────────┘
```

- The list is a `<ul>` of rows at least 36px high: the name left (`text-sm`, `CutText`), what stays right (`text-xs text-muted-foreground`). All the accounts are listed; the body scrolls, never "y 3 más".
- "Sus movimientos; queda el saldo" is for "Resumen compartido", "La cuenta y sus movimientos" for "Privada".
- Under it, `text-xs text-muted-foreground`: how to keep one, changing its Visibilidad before pairing. The partner's "Por cobrar" is listed too, and that line says that it can't be changed, only when there is one.
- **Nothing is removed while the new Mac can still cancel** (X-807, M7/N-710): the first Mac starts only when the new Mac's first sync has finished and it can no longer cancel, and then goes account by account. Otherwise a cancelled copy could
  leave an account's movements on neither Mac.
- It is a plain statement, not an error: no `destructive`, and the primary is the normal one.

### 3. El código

```
┌ Escribe este código en el otro Mac ────────────────┐
│                     482 913                        │
│          Vence en 1:42 · Quedan 3 intentos         │
│                                                    │
│ En el otro Mac abre Mr Krabs y elige "Unirme a un  │
│ hogar". Si ya lo usa: Ajustes → Otro Mac →         │
│ "Escribir un código…" o "Volver a vincular…".      │
│ Allá este Mac aparece como "MacBook Air de Ana".   │
│                                        [Cancelar]  │
└────────────────────────────────────────────────────┘
```

- **The code** is centred, in MASTER §3's hero figure size (28/36, 600, `tabular-nums`), in two groups of three. It is text that can't be selected or copied, and it has no copy button: it is read aloud or typed.
  A screen reader gets it digit by digit, from visually hidden text; the visible groups are `aria-hidden`.
- **Time and tries** under it, `text-sm text-muted-foreground`. A code lasts 2 minutes, takes 3 tries and pairs one Mac (DEC-806).
- **A try that failed** (a wrong code, or a connection that dropped during it): the line becomes `text-warning` with `CircleAlert`: "Un intento no resultó. Quedan 2 intentos." The code stays the same.
- **Expired** or **used up:** the code goes, and in its place there is the reason and the primary "Crear otro código". It never makes a new one by itself. Used up adds that, if nobody typed it, another device on the network is trying.
- **This Mac has no network, or it is blocked** *(M8/DEC-834)*: nobody can find the code meanwhile. A line between the time and tries and "En el otro Mac abre…", with `CircleAlert` in `warning` and `text-sm`, says which of the two it is, from when discovery says so
  until it stops. The code stays and its time goes on. If it expires meanwhile, the line stays beside "Crear otro código", as it was last known, until a new code has a
  known state of its own: discovery reports nothing without a code.
- **The first time,** in that same place, that macOS will ask for permission to use the local network, as in "Looking" below (`text-xs text-muted-foreground`). "No network" takes its place; with "blocked" both show, the network line first, because macOS's question may still be open.
- This Mac shows no name of who is trying: nothing is known about it until the code is right.

### 4. Falta el otro Mac

"Código correcto. Falta confirmar en el otro Mac." and "Cancelar". The other person can take as long as they need. The code and the countdown are gone. It ends in one of these ways:

- **Confirmed:** step 5.
- **Cancelled there, or the connection is lost:** the reason, and the primary "Crear otro código".
- **Refused** (below, under the new Mac's step 4): the same reason as there, told from this side, with only "Cerrar".

### 5. Vinculado

- `CircleCheck` in `success` and "Vinculado con el Mac de {nombre}", with its computer name under it (`text-xs text-muted-foreground`).
- When the other Mac is receiving everything for the first time: "Deja Mr Krabs abierto en los dos Mac hasta que termine de copiarse todo. Mientras tanto puedes seguir usando este."
- One button, "Listo" (primary); Esc does the same, and unpairs nothing. This Mac is usable as always; how it goes shows in the sidebar footer (MASTER §5.6).

## New Mac

### 1 and 3. Buscar y escribir el código

```
┌ Unirme a un hogar ─────────────────────────────────┐
│ En el otro Mac: Ajustes → Otro Mac → "Vincular     │
│ otro Mac…". Ahí aparece un código.                 │
│                                                    │
│ Mac encontrados                                    │
│ (•) MacBook Air de Ana                             │
│ ( ) Mac mini                                       │
│ Nombres sin verificar: el código confirma cuál es. │
│                                                    │
│ Código de 6 dígitos                                │
│ [ 482 913            ]                             │
│                             [Cancelar] [Continuar] │
└────────────────────────────────────────────────────┘
```

- The title is "Unirme a un hogar" on a Mac with no household, "Escribir un código" or "Volver a vincular" from Ajustes.
- **The list** is a radio group of the Macs that are showing a code now. The first one found is chosen. A Mac found later goes to the end, and none ever changes place. Over 5, it scrolls inside itself. The unverified line shows whenever there is a name on screen.
- **One that stops showing its code** stays in its place, `muted-foreground` with "Ya no aparece", while it is the chosen one; otherwise it goes. "Continuar" on it is a field error that uses up no try. If it shows a new code, its row comes back to life
  in its place. When none is left, "Buscando el otro Mac…" shows under the list.
- **The field** shows as soon as a Mac is found: one text input (`inputMode="numeric"`, `autocomplete="off"`, `tabular-nums`). It takes the six digits with or without a space, typed or pasted. Anything but six digits is a field error and doesn't use up a try.
- "Continuar" sends it; the sixth digit doesn't, because a slip would cost a try. While it is checked, the button reads "Comprobando…" and is locked (R4).

| State | What it shows |
|---|---|
| Looking | "Buscando el otro Mac…" (`muted-foreground`, `aria-busy`), and the first time that macOS will ask for permission to use the local network |
| None found after 10 s | It keeps looking, and the help below appears under the line |
| This Mac has no network *(M8/DEC-834)* | `CircleAlert` in `warning`, in the place of "Buscando el otro Mac…", without the help below: no Wi-Fi or cable with a local address. With a Mac in the list, under the list. It keeps trying |
| This Mac can't use the network | The same places and look, and the line about macOS's permission stays: macOS or a VPN is blocking it. It is one text for both, because the app can't tell them apart (X-803). It keeps trying |
| Wrong code | Field error, with the tries left. The field keeps its text, selected |
| Expired, used up or cancelled there | Form-level message: ask for another code on the other Mac. The field empties and the list goes on |
| Connection lost while the code is checked | Form-level message: nothing was paired, and the first Mac tells if the code still works: if it was right, or that was the last try, it is gone there. It has used up a try |

**Help when none is found,** a list with a title, in this order: the code has to be on screen on the other Mac; both on the same network, not one on the guest Wi-Fi; a VPN, off on both while pairing; the local network permission, with its place in
Ajustes del Sistema; and a Mac that already has another one paired has to unpair it first. There is no field to type an address (DEC-812).

The tries left are the ones this Mac has made against the chosen Mac's code: another Mac in the list, or a new code, starts again at 3. The first Mac's number is the one that rules, so "ese código ya no sirve" may come earlier.

### 4. Confirmar

Only now, with the code proved, do the household's name and the member's show here. What it asks depends on what this Mac has:

**a. Nothing yet.** Title "Unirte a «{hogar}»". "Entrarás como {yo}." and "¿No eres {yo}? Cancela: cada persona usa su propio Mac." Primary "Unirme". There is no choice of member: the first Mac's own can't be taken (DEC-813).

**b. Another household** (DEC-805), or the data of the person who is at the first Mac (below).

```
┌ ¿Reemplazar el hogar de este Mac? ─────────────────┐
│ Entrarás a "Casa Sur" como Pedro. El hogar de este │
│ Mac, "Casa Norte", se reemplaza por completo: sus  │
│ cuentas, movimientos y presupuestos no se juntan   │
│ con los del otro, ni se envían.                    │
│                                                    │
│ ⚠ Antes se guarda una copia en la carpeta de la    │
│ aplicación, pero desde Mr Krabs no se puede abrir. │
│ Si quieres poder volver a este hogar, cancela y    │
│ crea primero un respaldo en Ajustes → Respaldo.    │
│                                                    │
│ Escribe «Casa Norte» para confirmar                │
│ [                    ]                             │
│                [Cancelar] [Reemplazar y unirme]    │
└────────────────────────────────────────────────────┘
```

- "Reemplazar y unirme" is `destructive`. It stays enabled; with another text it shows the field error. Capitals and spaces at the ends don't matter.
- If the copy can't be saved, nothing is replaced: form-level message, and the dialog stays.
- **This same household, but as {nombre}** (DEC-823): this Mac once restored {nombre}'s backup, or it is one of {nombre}'s own Macs. The app can't tell which, so the screen is the same one, with the household's name typed. Two things change:
  - The body says whose data this Mac has, and the advice speaks of keeping what is here, because both households have the same name.
  - Under the body, `text-muted-foreground` as in a: whoever isn't {yo} cancels, which pairs nothing and changes nothing on either Mac. It also says what to do when this is {nombre}'s real Mac and the copy is on the other one: show the code here instead.
  - It always joins as {yo}: two Macs are never paired as the same person's.

**c. This same household, as {yo}** (a Mac that went back to an earlier copy, X-801). Title "Volver a vincular este Mac". "Este Mac ya tiene «{hogar}». No se reemplaza: sigue con sus datos y recibe lo que le falta." Primary "Vincular". It never sees b, nor the waiting screen.
An earlier copy can also hold whole accounts of the partner's: then the texts and the list of "Lo que cambia aquí" show under that sentence.

**Refused**, on both Macs, as a form-level message with only "Cerrar". Nothing is paired and the code is spent:

- The versions differ: which of the two to update. Each Mac says it from its side.
- One of the Macs couldn't save the pairing: each says which one *(M8/DEC-842)*.
- Both have the same device id, because the data of one was copied to the other, or restored there by a version that didn't give a new id yet *(M8/DEC-842)*: the same text on both. Its way out is a restore, which gives that Mac a new id (M7/N-700), so the text is only true once that is built. It is not a person who typed their own Mac's code: a Mac never lists itself.
- The other Mac refuses for a reason this version doesn't know, so it is a newer one *(M8/DEC-842)*: this Mac says so, and the other one its reason.
- This same household, this Mac's data isn't {nombre}'s, so it would keep it, and the two Macs together would have more than two members (M8/DEC-825, DEC-836). It happens when a backup from before the partner was added is restored and the partner is added
  again, on either Mac. Pairing would leave the partner twice, so it is refused, with the same text on both Macs: the app can't tell which one was restored. A copy that only lacks the partner is fine: that is c. When this Mac's data is
  {nombre}'s, it is b and the members aren't compared: what is replaced takes the partner added twice with it.
- This same household, and b would apply, but {yo} has the same name as {nombre}, whose data this Mac has (M8/DEC-841). Both names are the ones on the first Mac's own list, so one edit there settles it while that Mac shows the code (if the other one shows it next, its own list needs the edit too); capitals and spaces at the ends don't matter. Someone added that person a second time to a restored copy, and their real Mac would be replaced by it.
  It has its own text, on both Macs *(M8/DEC-842)*: the one above would send two members who really share a first name to restore a backup, which never helps them. They change one of the names. The check misses "Ana" and "Anita".

**Other endings of this step,** back on "Buscar y escribir el código" with a form-level message: cancelled on the first Mac, or the connection was lost (both need another code). If it is lost just as this Mac confirms, it can't know whether the first one heard: the
message says to unpair there if it shows as paired.

**Before the code or the search, on either Mac** *(M8/DEC-842)*: the pairing key is saved first. Meanwhile the dialog has a title, "Preparando la conexión…" in `text-muted-foreground` and "Cancelar"; the line is drawn only after a second. On the first Mac the title is "Vincular otro Mac", also when the key can't be saved, because there is no code to write yet; on the new Mac, its usual one. If the key can't be saved, a form-level message with only "Cerrar":
there is no code yet, and the other Mac isn't told.

**Anything unexpected, at any step, on either Mac** *(M8/DEC-842)*: a form-level message with only "Cerrar". It says to open Mr Krabs again on both, and to unpair on the other Mac if it shows as paired.

### 5. Primera sincronización

For a and b, the full window becomes §5.2's card (background, brand mark, language toggle), also when it started in Ajustes. The app can't be used until it ends (DEC-821), so no balance is ever seen half filled.

```
                    ◆
   Copiando «Casa Sur» a este Mac
   Quedan 1.240 datos

   Deja Mr Krabs abierto en los dos Mac.
   Cuando termine, se abre solo.
                                   [Cancelar]
```

- **The number** is in `text-sm tabular-nums`. It is the lowest seen so far: it can stand still, never go up (X-804). Before the first number: "Conectando…". At 0 and not finished: "Terminando…". There is no bar and no estimate of time.
- **Connection lost:** `Unplug` in `muted-foreground` and "Se cortó la conexión con el Mac de {nombre}. La copia sigue sola cuando los dos estén abiertos en la misma red." The number stays. Ten seconds later, the network part of the help above.
- **A problem that needs a person,** in the same place: updating, the clocks or a problem on the other Mac have MASTER §5.6's texts, and this Mac's data its own, because there is no "Sincronizar ahora" here. If macOS doesn't give the key *(M8/DEC-843)*, §5.6's text without its last sentence ("first sync, key not given"), because opening the app again goes on with the copy and there is nothing to unpair from here; while macOS asks, §5.6's sentence for it. Any other one, a key that is gone too, can't be solved here, because this Mac has no Ajustes yet: "La copia no puede seguir…", which says to cancel.
- **The app is closed and opened again:** it comes back to this screen and goes on.
- **"Cancelar"** asks first: "¿Cancelar la copia?", with "Seguir esperando" (`outline`, initial focus) and "Cancelar la copia" (`destructive`). This Mac is then as it was before: first run, or its former household and data. The other Mac stops
  listing it, when they are connected; if they aren't, the question says that it has to be unpaired there first.
- **It never ends under the question:** while "¿Cancelar la copia?" is open, this Mac doesn't save that it stays, nor says so to the other one, so "Cancelar la copia" always does what it says. "Seguir esperando" lets it end. While that is being saved, "Cancelar" is locked (R4).
- **When it ends:** Resumen, in Todo, as the partner. From then on it can't be cancelled, only unpaired.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| partner title | Primero, agrega a tu pareja | First, add your partner |
| partner body | El otro Mac será el de tu pareja, y todavía no está en este hogar. | The other Mac will be your partner's, and they aren't in this household yet. |
| partner already here *(M8/DEC-836)* | Si el Mac de tu pareja ya tiene «{hogar}» y en Ajustes → Hogar dice «(tú)» junto a su nombre, no la agregues: cancela y escribe aquí un código de su Mac. | If your partner's Mac already has “{household}”, and Settings → Household says “(you)” next to their name, don't add them: cancel and type a code from their Mac here. |
| partner stays | Queda en tu hogar aunque no termines de vincular. | They stay in your household even if you don't finish pairing. |
| partner action | Agregar y seguir | Add and continue |
| changes title | Lo que cambia en este Mac | What changes on this Mac |
| changes body | Estas cuentas son de {nombre} y no están como «Completa». Cuando su Mac tenga una cuenta entera, de este se quita lo que dice aquí: | These accounts are {name}'s and aren't set to “Full”. Once their Mac has all of an account, what it says here is removed from this one: |
| removes transactions | Sus movimientos; queda el saldo | Its transactions; the balance stays |
| removes all | La cuenta y sus movimientos | The account and its transactions |
| changes how | Pasa cuenta por cuenta, no todas a la vez. Los gastos compartidos se quedan, sin decir la cuenta. Si su Mac no llega a recibir una cuenta, aquí no se quita nada de ella. | It happens account by account, not all at once. Shared expenses stay, without naming the account. If their Mac never receives an account, nothing of it is removed here. |
| changes keep | Para conservar una entera en los dos Mac, cancela y pon su Visibilidad en «Completa». | To keep one whole on both Macs, cancel and set its Visibility to “Full”. |
| changes receivable | «Por cobrar» no se puede cambiar. | “Por cobrar” can't be changed. |
| show code | Mostrar código | Show code |
| code title | Escribe este código en el otro Mac | Type this code on the other Mac |
| code (hidden) | Código: {dígitos, uno por uno} | Code: {digits, one by one} |
| code time and tries one / other | Vence en {m:ss} · Queda {n} intento / Quedan {n} intentos | Expires in {m:ss} · {n} try left / {n} tries left |
| code 30 s (hidden) | El código vence en 30 segundos. | The code expires in 30 seconds. |
| code where | En el otro Mac abre Mr Krabs y elige «Unirme a un hogar». Si ya lo usa: Ajustes → Otro Mac → «Escribir un código…» o «Volver a vincular…». | On the other Mac open Mr Krabs and choose “Join a household”. If it is already in use: Settings → Other Mac → “Type a code…” or “Pair again…”. |
| code this name | Allá este Mac aparece como «{equipo}». | There, this Mac shows as “{computer}”. |
| try failed one / other | Un intento no resultó. Queda {n} intento. / Un intento no resultó. Quedan {n} intentos. | One try didn't work. {n} try left. / One try didn't work. {n} tries left. |
| expired | El código venció. | The code expired. |
| used up | Se usaron los 3 intentos y el código ya no sirve. Si nadie lo escribió en el otro Mac, hay otro aparato en tu red probando: si se repite, hazlo en otra red. | All 3 tries were used and the code no longer works. If nobody typed it on the other Mac, another device on your network is trying: if it happens again, use another network. |
| new code | Crear otro código | Create another code |
| waiting title | Falta el otro Mac | Now the other Mac |
| waiting body | Código correcto. Falta confirmar en el otro Mac. | The code is right. Now confirm on the other Mac. |
| other cancelled | Se canceló en el otro Mac. No se vinculó nada. | It was cancelled on the other Mac. Nothing was paired. |
| paired | Vinculado con el Mac de {nombre} | Paired with {name}'s Mac |
| paired first sync | Deja Mr Krabs abierto en los dos Mac hasta que termine de copiarse todo. Mientras tanto puedes seguir usando este. | Keep Mr Krabs open on both Macs until everything is copied. Meanwhile you can go on using this one. |
| done | Listo | Done |
| join title | Unirme a un hogar | Join a household |
| type title | Escribir un código | Type a code |
| again title | Volver a vincular | Pair again |
| join where | En el otro Mac: Ajustes → Otro Mac → «Vincular otro Mac…». Ahí aparece un código. | On the other Mac: Settings → Other Mac → “Pair another Mac…”. A code appears there. |
| looking | Buscando el otro Mac… | Looking for the other Mac… |
| permission | Si macOS pregunta si Mr Krabs puede buscar aparatos en tu red local, elige Permitir. | If macOS asks whether Mr Krabs can find devices on your local network, choose Allow. |
| found | Mac encontrados | Macs found |
| found (hidden) | Apareció {equipo}. | {computer} appeared. |
| unverified | Nombres sin verificar: el código confirma cuál es. | Unverified names: the code confirms which one it is. |
| gone | Ya no aparece | No longer there |
| code field | Código de 6 dígitos | 6-digit code |
| code shape | Escribe los 6 dígitos. | Type the 6 digits. |
| code gone | Ese Mac ya no muestra un código. | That Mac isn't showing a code any more. |
| continue / checking | Continuar / Comprobando… | Continue / Checking… |
| wrong code one / other | El código no corresponde a ese Mac. Queda {n} intento. / El código no corresponde a ese Mac. Quedan {n} intentos. | The code doesn't match that Mac. {n} try left. / The code doesn't match that Mac. {n} tries left. |
| code no longer works | Ese código ya no sirve. Crea otro en el otro Mac y escríbelo aquí. | That code no longer works. Create another on the other Mac and type it here. |
| lost while checking *(M8/DEC-824)* | Se cortó la conexión y no se vinculó nada. Si el otro Mac todavía muestra un código, escríbelo aquí; si no, crea otro allá. | The connection was lost and nothing was paired. If the other Mac still shows a code, type it here; if not, create another there. |
| other cancelled, new Mac | Se canceló en el otro Mac y no se vinculó nada. Para seguir, crea otro código allá. | It was cancelled on the other Mac and nothing was paired. To go on, create another code there. |
| lost after the code, first Mac | Se cortó la conexión y no se vinculó nada. | The connection was lost and nothing was paired. |
| lost after the code, new Mac | Se cortó la conexión y no se vinculó nada. Crea otro código en el otro Mac y escríbelo aquí. | The connection was lost and nothing was paired. Create another code on the other Mac and type it here. |
| lost while confirming | Se cortó la conexión justo al confirmar. Si el otro Mac dice que están vinculados, desvincúlalo allá; después crea otro código. | The connection was lost just as you confirmed. If the other Mac says they are paired, unpair it there; then create another code. |
| none title | ¿No aparece? Revisa esto: | Not there? Check this: |
| none code | El otro Mac muestra un código en este momento. | The other Mac is showing a code right now. |
| none network | Los dos están en la misma red, y ninguno en la Wi-Fi de invitados. | Both are on the same network, and neither is on the guest Wi-Fi. |
| none vpn | Si usas una VPN, apágala en los dos mientras los vinculas. | If you use a VPN, turn it off on both while you pair them. |
| none permission | Mr Krabs está activado en Ajustes del Sistema → Privacidad y seguridad → Red local, en los dos. | Mr Krabs is turned on in System Settings → Privacy & Security → Local Network, on both. |
| none second | Si allá ya hay un Mac vinculado, hay que desvincularlo primero. | If a Mac is already paired there, it has to be unpaired first. |
| blocked | Este Mac no puede buscar en la red. Activa Mr Krabs en Ajustes del Sistema → Privacidad y seguridad → Red local; si usas una VPN, apágala mientras los vinculas. | This Mac can't search the network. Turn on Mr Krabs in System Settings → Privacy & Security → Local Network; if you use a VPN, turn it off while you pair them. |
| no network, either Mac *(M8/DEC-834)* | Este Mac no está conectado a una red local. Conéctalo por Wi-Fi o por cable a la misma red que el otro Mac. | This Mac isn't connected to a local network. Connect it by Wi-Fi or cable to the same network as the other Mac. |
| blocked, first Mac *(M8/DEC-834)* | Este Mac no puede usar la red. Activa Mr Krabs en Ajustes del Sistema → Privacidad y seguridad → Red local; si usas una VPN, apágala mientras los vinculas. | This Mac can't use the network. Turn on Mr Krabs in System Settings → Privacy & Security → Local Network; if you use a VPN, turn it off while you pair them. |
| confirm title | Unirte a «{hogar}» | Join “{household}” |
| confirm as | Entrarás como {yo}. | You will join as {me}. |
| confirm not you | ¿No eres {yo}? Cancela: cada persona usa su propio Mac. | Not {me}? Cancel: each person uses their own Mac. |
| confirm action | Unirme | Join |
| replace title | ¿Reemplazar el hogar de este Mac? | Replace this Mac's household? |
| replace body | Entrarás a «{hogar}» como {yo}. El hogar de este Mac, «{actual}», se reemplaza por completo: sus cuentas, movimientos y presupuestos no se juntan con los del otro, ni se envían. | You will join “{household}” as {me}. This Mac's household, “{current}”, is replaced completely: its accounts, transactions and budgets aren't combined with the other's, or sent. |
| replace copy | Antes se guarda una copia en la carpeta de la aplicación, pero desde Mr Krabs no se puede abrir. Si quieres poder volver a este hogar, cancela y crea primero un respaldo en Ajustes → Respaldo. | A copy is saved first in the app's folder, but Mr Krabs can't open it. If you want to be able to come back to this household, cancel and create a backup first in Settings → Backup. |
| replace body, {nombre}'s data *(M8/DEC-824)* | Este Mac tiene los datos de {nombre} en este mismo hogar. Entrarás a «{hogar}» como {yo}: lo que hay en este Mac se reemplaza por completo, y lo que solo está aquí no se junta con lo del otro, ni se envía. | This Mac has {name}'s data, in this same household. You will join “{household}” as {me}: what is on this Mac is replaced completely, and what is only here isn't combined with the other's, or sent. |
| replace copy, {nombre}'s data *(M8/DEC-824)* | Antes se guarda una copia en la carpeta de la aplicación, pero desde Mr Krabs no se puede abrir. Si quieres conservar lo que hay en este Mac, cancela y crea primero un respaldo en Ajustes → Respaldo. | A copy is saved first in the app's folder, but Mr Krabs can't open it. If you want to keep what is on this Mac, cancel and create a backup first in Settings → Backup. |
| replace not you, {nombre}'s data *(M8/DEC-824)* | ¿No eres {yo}? Cancela. Si este es el Mac de {nombre}, muestra aquí el código y escríbelo en el de {yo}: se vincula un Mac de cada persona. | Not {me}? Cancel. If this is {name}'s Mac, show the code here and type it on {me}'s: one Mac of each person is paired. |
| replace field | Escribe «{actual}» para confirmar | Type “{current}” to confirm |
| replace mismatch | No es el nombre del hogar de este Mac. | That isn't the name of this Mac's household. |
| replace action | Reemplazar y unirme | Replace and join |
| replace no copy | No se pudo guardar la copia, así que no se reemplazó nada. Revisa que quede espacio en el disco e inténtalo de nuevo. | The copy couldn't be saved, so nothing was replaced. Check that there is space on the disk and try again. |
| same title | Volver a vincular este Mac | Pair this Mac again |
| same body | Este Mac ya tiene «{hogar}». No se reemplaza: sigue con sus datos y recibe lo que le falta. | This Mac already has “{household}”. It isn't replaced: it goes on with its data and receives what it lacks. |
| same action | Vincular | Pair |
| pairing, update here | Este Mac tiene una versión anterior de Mr Krabs. Actualízalo aquí y vincula de nuevo. | This Mac has an earlier version of Mr Krabs. Update it here and pair again. |
| pairing, update there | El otro Mac tiene una versión anterior de Mr Krabs. Actualízalo allá y vincula de nuevo. | The other Mac has an earlier version of Mr Krabs. Update it there and pair again. |
| preparing title, first Mac *(M8/DEC-842)* | Vincular otro Mac | Pair another Mac |
| preparing *(M8/DEC-843)* | Preparando la conexión… Si macOS pide la contraseña de este Mac, es para guardar la clave con la que se conecta al otro: escríbela. | Getting the connection ready… If macOS asks for this Mac's password, it is to save the key it connects to the other one with: type it. |
| key not saved, this Mac *(M8/DEC-842)* | Este Mac no pudo guardar la clave para conectarse con el otro, y no se vinculó nada. Inténtalo de nuevo; si macOS pide la contraseña de este Mac, escríbela. | This Mac couldn't save the key to connect with the other one, and nothing was paired. Try again; if macOS asks for this Mac's password, type it. |
| pairing not saved, this Mac *(M8/DEC-842)* | Este Mac no pudo guardar la vinculación, y no se vinculó nada. Revisa que quede espacio en el disco e inténtalo con otro código. | This Mac couldn't save the pairing, and nothing was paired. Check that there is space on the disk and try with another code. |
| pairing not saved, the other Mac *(M8/DEC-842)* | El otro Mac no pudo guardar la vinculación, y no se vinculó nada. Allá dice qué hacer. | The other Mac couldn't save the pairing, and nothing was paired. It says there what to do. |
| same data *(M8/DEC-842)* | Uno de estos Mac tiene una copia de los datos del otro, y Mr Krabs los toma por el mismo Mac. No se vinculó nada. En uno de los dos, crea un respaldo en Ajustes → Respaldo y restáuralo ahí mismo; después, crea otro código. | One of these Macs has a copy of the other's data, and Mr Krabs takes them for the same Mac. Nothing was paired. On one of them, create a backup in Settings → Backup and restore it right there; then create another code. |
| unknown refusal *(M8/DEC-842)* | El otro Mac no aceptó por un motivo que esta versión de Mr Krabs no conoce, y no se vinculó nada. Mira allá qué dice. Después, actualiza Mr Krabs en este Mac y vincula de nuevo. | The other Mac refused for a reason this version of Mr Krabs doesn't know, and nothing was paired. See what it says there. Then update Mr Krabs on this Mac and pair again. |
| unexpected *(M8/DEC-842)* | Algo falló y este Mac no quedó vinculado. Cierra y abre Mr Krabs en los dos Mac e inténtalo con otro código. Si el otro Mac dice que están vinculados, desvincúlalo allá primero. | Something went wrong and this Mac wasn't paired. Close and open Mr Krabs on both Macs and try with another code. If the other Mac says they are paired, unpair it there first. |
| same name *(M8/DEC-843)* | En «{hogar}» hay dos personas que se llaman {nombre}, así que no se vinculó nada. Si son la misma, en el Mac donde restauraste un respaldo restaura uno de antes de agregarla por segunda vez; luego, sin agregar a nadie en ese Mac, escribe ahí un código del otro. Si son dos personas, cambia uno de los nombres en Ajustes → Hogar, en el Mac que mostró el código, y crea otro. | In “{household}” there are two people called {name}, so nothing was paired. If they are the same person, on the Mac where you restored a backup, restore one from before they were added a second time; then, without adding anyone on that Mac, type a code from the other one there. If they are two people, change one of the names in Settings → Household, on the Mac that showed the code, and create another. |
| other members *(M8/DEC-834)* | Los dos Mac tienen «{hogar}», pero con miembros distintos, así que no se vinculó nada. En el que restauraste un respaldo, restaura uno de antes de agregar por segunda vez a la misma persona. Luego, sin agregar a nadie, escribe en ese Mac un código del otro. | Both Macs have “{household}”, but with different members, so nothing was paired. On the one where you restored a backup, restore one from before the same person was added a second time. Then, without adding anyone, type a code from the other one on that Mac. |
| first sync title | Copiando «{hogar}» a este Mac | Copying “{household}” to this Mac |
| first sync left one / other | Queda {n} dato / Quedan {n} datos | {n} item left / {n} items left |
| first sync connecting / ending | Conectando… / Terminando… | Connecting… / Finishing… |
| first sync body | Deja Mr Krabs abierto en los dos Mac. Cuando termine, se abre solo. | Keep Mr Krabs open on both Macs. It opens by itself when it's done. |
| first sync lost | Se cortó la conexión con el Mac de {nombre}. La copia sigue sola cuando los dos estén abiertos en la misma red. | The connection with {name}'s Mac was lost. The copy goes on by itself when both are open on the same network. |
| first sync back (hidden) | Volvió la conexión. | The connection is back. |
| first sync, key not given *(M8/DEC-843)* | Este Mac no pudo leer la clave con la que se conecta al Mac de {nombre}, y la sincronización está detenida. Cierra y abre Mr Krabs; cuando macOS pida la contraseña de este Mac, escríbela y elige Permitir siempre. | This Mac couldn't read the key it uses to connect to {name}'s Mac, and syncing is stopped. Close and open Mr Krabs; when macOS asks for this Mac's password, type it and choose Always Allow. |
| first sync stopped *(M8/DEC-824)* | La copia no puede seguir. Cancela y vincula los dos Mac de nuevo con otro código. | The copy can't go on. Cancel and pair both Macs again with another code. |
| first sync, this Mac's data *(M8/DEC-824)* | No se pudieron guardar los datos en este Mac. Revisa que quede espacio en el disco; después cierra y abre Mr Krabs, y la copia sigue. | The data couldn't be saved on this Mac. Check that there is space on the disk; then close and open Mr Krabs, and the copy goes on. |
| first sync done (hidden) | Listo: la copia terminó. | Done: the copy has finished. |
| stop title | ¿Cancelar la copia? | Cancel the copy? |
| stop body | Este Mac queda como estaba antes de vincularlo. Para intentarlo de nuevo necesitarás otro código. | This Mac goes back to how it was before pairing. To try again you will need another code. |
| stop body, not connected | El Mac de {nombre} todavía mostrará este como vinculado: desvincúlalo allá antes de intentarlo de nuevo. | {name}'s Mac will still show this one as paired: unpair it there before you try again. |
| stop keep / stop action | Seguir esperando / Cancelar la copia | Keep waiting / Cancel the copy |
| cancel / back / close | Cancelar / Volver / Cerrar | Cancel / Back / Close |
| macOS permission prompt (the system shows it) | Mr Krabs busca el otro Mac de tu hogar en tu red para sincronizarse con él. No usa internet. | Mr Krabs looks for your household's other Mac on your network to sync with it. It doesn't use the internet. |

## Keyboard

- Tab follows the screen's order. In the list of Macs, ↑ ↓ move and choose (native radios); then the field, "Cancelar" and "Continuar".
- Enter in the code field is "Continuar"; Enter in the replacement field is "Reemplazar y unirme". A held key counts once.
- Esc is "Cancelar", except while something is being sent (R4). In the first sync it opens the question, and in the question it goes back to waiting.

## Focus (MASTER §7.3)

- **Each new step:** its title (`tabIndex=-1`), so an Enter pressed twice never confirms what wasn't read. Exceptions: step 1 of the first Mac goes to Nombre; "¿Reemplazar…?" and "¿Cancelar la copia?" go to their safe button.
- **Buscar:** opens on the title. The first Mac found doesn't move the focus: the list and the field appear below, and it is announced.
- **Wrong code:** the field. **Expired, used up, cancelled, connection lost:** the field on the new Mac, "Crear otro código" on the first; after pressing it, the title, and the new code is announced.
- **Refused:** the message, then "Cerrar". **The copy couldn't be saved** before replacing: the message, with the dialog as it was.
- **Closed without pairing:** the button that opened it (R11 b); on first run, "Unirme a un hogar". **"Listo":** the card's "Sincronizar ahora" (`pages/settings.md`), because the opener is gone (R11 a); if that isn't shown, the page title (R11 d).
- **First sync:** its title. When it ends, Resumen's title (R13). Cancelled: first run's title or, with a household, Ajustes' title.

## Scrolling

- The dialog's body scrolls between header and footer (MASTER §7.4), so the buttons are in view at 1024×700 with the help, or with many accounts, showing. First run's card scrolls with the window.

## Late results

- **What the other Mac does arrives by itself**: a try, a cancel, the confirmation. Each one changes the step only if its dialog is still open for that same code; anything about an earlier code is dropped (R9).
- **The copy ends while "¿Cancelar la copia?" is open:** it waits for the answer (step 5).
- **Both act at once:** a code proved as it expires counts as proved. "Cancelar" pressed as the other Mac confirms: the first Mac decides, because the pairing counts when it answers. If it had answered, its dialog shows "Vinculado" and Ajustes can unpair; if not, the new Mac says it was cancelled.
- **While a step is being sent,** its buttons are locked and it can't be closed (R4).
- **The screen locks or the Mac sleeps:** the 2 minutes go on.
- **Language switched on first run:** the texts change and nothing restarts.

## Accessibility (axe)

- A polite live region says: the first Mac found; a new code; tries that failed; 30 seconds left, once; no network or a blocked one, once each time it appears; that the connection is being prepared, if it shows; expired; code right; connection lost and back; the end of the first sync. The countdown and the number of items left are never announced as they change.
- U1's Vitest tests include an axe check (M9/DEC-903 Q8) of each step on each Mac, with none found, with a wrong code, with the replacement open and with the first sync interrupted.

## What the build has to provide

Not for the reader of the screens: what each slice has to make true for the texts above.

| Slice | What |
|---|---|
| N2 | the state of the code (time left, tries left, a failed try, expired, used up), and on the new Mac whether the code was wrong or no longer valid; no name of who tries |
| N2, C2 | nothing is kept as paired on either Mac before the new Mac confirms and the first one answers; a cancel or a lost connection before that leaves both as they were; a refusal reaches both |
| N2 | the same Mac is recognised when it shows a new code, from its random name of that launch (DEC-811) |
| N3 | only the Mac showing a code gives a readable name; names capped and cleaned; whether this Mac has no network or can't use it, from its failed sends (X-803, X-815) |
| C1 | the computer name of the paired Mac, exchanged after the code; the macOS prompt's text, in both languages |
| C2 | the household's and the member's name only after the code; which of a, b or c applies (this same household as the first Mac's person is b, DEC-823), and joining always as the partner; the partner's accounts that lose something here and what stays of each |
| C2 | during the first sync, the former household stays until the copy is complete, so "Cancelar" can go back to it; closing the app doesn't lose what arrived |
| M7, C2 | **the first Mac removes nothing until the new Mac's first sync has finished and it can no longer cancel** (X-807, M7/N-710), even for an account already confirmed. Then C2 calls M7's function for that peer; it is safe to call twice |
| C2, N4 | the new Mac first saves for good that it stays, and only then sends "first sync finished"; it repeats it at every connection until the first Mac confirms it. A Mac that keeps its data (4c) sends it too, once it has what it lacked |
| C2, N4 | **in 4c the new Mac may remove too** (an earlier copy with the partner's accounts whole), so the first Mac sends it the same signal once it has received what it lacked. Without it nothing is ever removed there |
| C2 | for this same household, first whose data the new Mac has: the first Mac's person's is b, with no comparison of members (DEC-836), but refused if the member it would join as has that person's name on the first Mac's list (DEC-841). Otherwise the members of both Macs are compared by id before c is offered: more than two in all is refused, and nothing changes |
| C2 | a Mac that never joined doesn't count as paired (M8/N-805): with no pairing in progress, a row without `paired_at` isn't listed or trusted, and the next pairing replaces it. C2 sets `paired_at` on both Macs when joining really starts, not when the code is accepted (M8/X-823). So a pairing that couldn't be undone, or that a crash cut short, needs no text of its own: it ends with its original reason |
| M7 | a restored backup gets a new device id (M7/N-700), before U1 lets anyone pair: "same data" sends people to a restore |
| N4 | how much is left on the receiving Mac |
