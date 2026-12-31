# Pattern: Sync status (not built)

Part of [MASTER.md](../MASTER.md), §5.6. "§" numbers are MASTER's, and `pages/` files override this one. Read it for the sync state in the sidebar and in Ajustes.

One state, chosen by Rust, shown in the sidebar footer and in Ajustes → Otro Mac (`pages/settings.md`), so they never disagree.
{nombre} is the other member's name. New here: `CircleAlert` in `warning`, for something that waits for a person. It isn't `destructive`, because nothing is wrong with the data, nor `TriangleAlert`, which in the sidebar means conflicts (§5.5).

| State | Icon | Word | When |
|---|---|---|---|
| Up to date | `CircleCheck`, `success` | Al día | connected, and neither Mac has anything left to send |
| Syncing | `RefreshCw`, `muted-foreground`, still | Sincronizando | something is being sent or received |
| Not reachable | `Unplug`, `muted-foreground` | Sin conexión | no connection with the other Mac. It is the usual state with the other one closed, so it is never a warning |
| Needs you | `CircleAlert`, `warning` | Revisar | sync is stopped until a person does something (the problems below) |

**This Mac has no network, or it is blocked**: "Sin conexión", with a sentence of its own, because the other Mac isn't the cause. Blocked isn't "Revisar", though a denied permission waits for a person: a VPN may be on by choice, and the app can't tell them apart.

**While macOS asks for the key**: "Sin conexión" too, with the sentence that says why it asks. If it isn't given, "Revisar".

"Revisar" holds over the others until its cause is gone. Conflicts are not one of its causes: they have their own item (§5.5).

**In the sidebar footer**

- **Only while a Mac is paired**, or while this one has to be paired again. Otherwise the row is as before: the app doesn't advertise sync there.
- A ghost button at the left end of Ajustes' row, 32px high: the icon (14px) and the word, `text-xs text-foreground`. Its accessible name is "Sincronización: {estado}". It takes the space Ajustes and ES/EN leave, 111px with 4px at each side of its
  content. The word is never cut: the widest, "Sincronizando", measures 107px, and an ellipsis after it wouldn't fit (116px).
- It opens a `Popover` (288px, above the button): "Mac de {nombre}" (`text-sm font-medium`), the state's sentence or the problem's text, the last sync (or that the first one isn't finished, as in Ajustes), "Sincronizar ahora" (`outline`, small; it works as in Ajustes, and it is missing in the same cases) and the
  link "Ver en Ajustes", which goes to the card. When nothing is found it says only "No se encontró el Mac de {nombre}."; the list of what to check is in Ajustes. Problems are solved there: no pairing or unpairing starts from the popover.
- **Pair again, this Mac**: the popover's title is "Otro Mac", with no name. The copy may be of {nombre}'s own data (`pages/vincular.md`, 4b), and then the name would be the wrong one.
- **No number in the row:** how much is left shows only in a first sync, on its own screen (`pages/vincular.md`).
- A change of state is announced (`role="status"`) only when it becomes "Revisar", or as the answer to "Sincronizar ahora". Syncing goes on in silence, with no toast.
- A state shorter than a second isn't drawn, so the word doesn't flicker with every change that is sent.

**Problems** (state "Revisar"). Each says what to do and on which Mac. The ledger works as always meanwhile. When there are several, the first of this order shows, with "pair again" first, then "unpaired by the other", before any other. Where each comes from, in `SyncError`'s words:
`UpdateNeeded` (its `this_mac` says which), or the network's own version check · `OtherHousehold` · refused by the other Mac · `IdentityReset`, told to the other Mac by the closing message · `ClockAhead` · `TooLarge` · `Malformed`, or the same answer twice ·
`Storage` · any of them on the other Mac · the Keychain, when it doesn't give this Mac its key, or no longer has it (C1). `UnknownPeer` on this Mac means it was unpaired **here**: that is the state "not paired", not a problem.

| Problem | es-CL | en |
|---|---|---|
| update this Mac | Este Mac tiene una versión anterior de Mr Krabs. Actualízalo aquí y la sincronización sigue sola. | This Mac has an earlier version of Mr Krabs. Update it here and syncing goes on by itself. |
| update the other | El Mac de {nombre} tiene una versión anterior de Mr Krabs. Actualízalo allá; aquí no hay que hacer nada. | {name}'s Mac has an earlier version of Mr Krabs. Update it there; there is nothing to do here. |
| another household | Este Mac y el de {nombre} tienen hogares distintos, y no se mezclan. Desvincúlalo aquí. Si quieres juntarlos, vincúlalos de nuevo: el que escribe el código entra al hogar del otro. | This Mac and {name}'s have different households, and they don't mix. Unpair it here. If you want them together, pair them again: the one that types the code joins the other's household. |
| unpaired by the other | El Mac de {nombre} ya no está vinculado con este: lo desvincularon allá o se restauró un respaldo. Este Mac conserva sus datos. Desvincúlalo aquí también para poder vincularlos de nuevo. | {name}'s Mac is no longer paired with this one: it was unpaired there or a backup was restored. This Mac keeps its data. Unpair it here too, so they can be paired again. |
| pair again, this Mac | Este Mac volvió a una copia anterior de sus datos. Siguen aquí, pero hay que vincularlo de nuevo: en el otro Mac, desvincula este y muestra un código; escríbelo aquí. | This Mac went back to an earlier copy of its data. The data is still here, but it has to be paired again: on the other Mac, unpair this one and show a code; type it here. |
| pair again, the other Mac | El Mac de {nombre} volvió a una copia anterior de sus datos. Desvincúlalo aquí y vincúlalos de nuevo: recibirá lo que le falta. | {name}'s Mac went back to an earlier copy of its data. Unpair it here and pair them again: it will receive what it lacks. |
| clocks apart | El Mac de {nombre} tiene cambios con fecha de más de un día después de la de este. Revisa en los dos Ajustes del Sistema → General → Fecha y hora. Si las dos están bien, la sincronización sigue sola cuando llegue esa fecha. | {name}'s Mac has changes dated more than a day after this one's date. Check System Settings → General → Date & Time on both. If both are right, syncing goes on by itself when that date comes. |
| too large, a transaction | «{descripción}», del {fecha}, tiene demasiados datos para enviarse. Acorta su nota o divídelo en varios movimientos, y sincroniza de nuevo. | “{description}”, from {date}, has too much data to be sent. Shorten its note or split it into several transactions, and sync again. |
| too large, anything else | Hay un dato demasiado grande para enviarse, y la sincronización se detuvo. Actualiza Mr Krabs en los dos Mac y sincroniza de nuevo. | Something is too large to be sent, and syncing stopped. Update Mr Krabs on both Macs and sync again. |
| can't be read, or no progress | Lo que llegó del Mac de {nombre} no se pudo leer. No se cambió nada con eso. Actualiza Mr Krabs en los dos y sincroniza de nuevo; si se repite, desvincúlalos y vincúlalos otra vez. | What came from {name}'s Mac couldn't be read. Nothing was changed with it. Update Mr Krabs on both and sync again; if it happens again, unpair them and pair them once more. |
| this Mac's data | No se pudieron leer o guardar los datos de este Mac. Revisa que quede espacio en el disco, cierra y abre Mr Krabs, y sincroniza de nuevo. | This Mac's data couldn't be read or saved. Check that there is space on the disk, close and open Mr Krabs, and sync again. |
| a problem on the other Mac | La sincronización se detuvo en el Mac de {nombre}. Abre Mr Krabs allá: dice qué hacer. | Syncing stopped on {name}'s Mac. Open Mr Krabs there: it says what to do. |
| the pairing key can't be read | Este Mac no pudo leer la clave con la que se conecta al Mac de {nombre}, y la sincronización está detenida. Cierra y abre Mr Krabs; cuando macOS pida la contraseña de este Mac, escríbela y elige Permitir siempre. Si no resulta, desvincúlalos en los dos Mac y vincúlalos de nuevo. | This Mac couldn't read the key it uses to connect to {name}'s Mac, and syncing is stopped. Close and open Mr Krabs; when macOS asks for this Mac's password, type it and choose Always Allow. If that doesn't work, unpair them on both Macs and pair them again. |
| the pairing key is gone | La clave con la que este Mac se conecta al Mac de {nombre} ya no está, y la sincronización está detenida. Este Mac conserva sus datos. Desvincúlalos en los dos Mac y vincúlalos de nuevo. | The key this Mac uses to connect to {name}'s Mac is gone, and syncing is stopped. This Mac keeps its data. Unpair them on both Macs and pair them again. |

**The other texts.** With no description, "too large" shows what the list shows for that transaction (`pages/transactions.md`), else its category.

| Key | es-CL | en |
|---|---|---|
| words | Al día / Sincronizando / Sin conexión / Revisar | Up to date / Syncing / Unreachable / Needs you |
| accessible name | Sincronización: {estado} | Sync: {state} |
| sentence, up to date | No queda nada por enviar ni por recibir. | There is nothing left to send or receive. |
| sentence, syncing | Pasando cambios con el Mac de {nombre}. | Exchanging changes with {name}'s Mac. |
| sentence, not connected | El Mac de {nombre} no está abierto o no está en esta red. Se sincronizan solos cuando se encuentren. | {name}'s Mac isn't open or isn't on this network. They sync by themselves when they find each other. |
| sentence, no network | Este Mac no está conectado a una red local. Se sincronizan solos cuando los dos estén en la misma. | This Mac isn't connected to a local network. They sync by themselves when both are on the same one. |
| sentence, blocked | Este Mac no puede usar la red. Activa Mr Krabs en Ajustes del Sistema → Privacidad y seguridad → Red local; si usas una VPN, apágala para sincronizar. | This Mac can't use the network. Turn on Mr Krabs in System Settings → Privacy & Security → Local Network; if you use a VPN, turn it off to sync. |
| sentence, waiting for the key | Esperando la clave para conectarse al Mac de {nombre}. Si macOS pide la contraseña de este Mac, es para esto: escríbela y elige Permitir siempre. | Waiting for the key to connect to {name}'s Mac. If macOS asks for this Mac's password, this is why: type it and choose Always Allow. |
| see in settings | Ver en Ajustes | See in Settings |

**Focus:** the popover opens on its first control and Esc returns to the button. If the button goes while it had focus (unpaired from the other Mac), the page title (§7.3 R11 d). **Scrolling:** the footer never scrolls; the popover fits at
1024×700. **Late results:** a state that arrives with the popover open changes it in place and moves no focus. **Accessibility (axe):** the sidebar's axe check adds each state and the popover open.

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| All | The whole section, unless a row below says otherwise | M8/DEC-822 |
| All | This Mac has no network, or it is blocked | M8/DEC-842, X-803 |
| All | While macOS asks for the key | M8/DEC-842 |
| All | Pair again, this Mac | M8/DEC-824 |
| All | pair again, this Mac | M8/DEC-824 |
| All | the pairing key can't be read | M8/DEC-842 |
| All | the pairing key is gone | M8/DEC-842 |
| All | sentence, no network | M8/DEC-842 |
| All | sentence, blocked | M8/DEC-842 |
| All | sentence, waiting for the key | M8/DEC-842 |
