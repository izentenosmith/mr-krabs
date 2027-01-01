# Page: Bloqueo (the lock screen)

> **Status:** approved, M9/DEC-979. Built in two parts: this screen first, switched off (nothing locks until there is an encrypted database); then what tells it that the Mac locked, slept or went unused.

Overrides and extends [MASTER.md](../MASTER.md). It takes the place of the whole window while Mr Krabs is locked (MASTER §5.7). It is not a route: the page behind stays in memory, so a half-filled form
isn't lost, and nothing of it can be seen, focused, clicked, copied or read by a screen reader.

- **Lens (M3):** lens-independent.
- Rust decides when it locks and refuses every command but the screen's own two; the page only shows it.
- A Mac without the security chip never sees it, because it never locks.

## Layout

The first screen's centred card (MASTER §5.2) on `background`: the 40px brand mark, one `h1` inside `main`, a `muted-foreground` line and one full-width default button. No sidebar, no skip link, no language toggle.

```
┌──────────────────────────────────────┐
│ (mark)                               │
│ Mr Krabs está bloqueado              │
│ Ábrelo con Touch ID o con la         │
│ contraseña de este Mac.              │
│ [           Desbloquear            ] │
└──────────────────────────────────────┘
```

## States

| State | es-CL | en | Look |
|---|---|---|---|
| Locked, title | Mr Krabs está bloqueado | Mr Krabs is locked | `h1`, in every state |
| Locked, line | Ábrelo con Touch ID o con la contraseña de este Mac. | Open it with Touch ID or this Mac's password. | muted |
| Button | Desbloquear | Unlock | default button, in every state |
| Asking | Confirma en la ventana de macOS. | Confirm in the macOS window. | muted; the button is locked (MASTER §7.3 R4) |
| Opening the data | Abriendo tus datos… | Opening your data… | as asking |
| Cancelled | Sigue bloqueado. Intenta de nuevo cuando quieras. | Still locked. Try again whenever you like. | muted, not an error |
| Not answering, or any unknown failure | No se pudo desbloquear. Intenta de nuevo; si sigue igual, reinicia el Mac. | It couldn't be unlocked. Try again; if nothing changes, restart the Mac. | `ErrorAlert` |
| Key from a newer version | Tus datos están protegidos por una versión más nueva de Mr Krabs. Instálala para abrirlos. No se cambió nada. | Your data is protected by a newer version of Mr Krabs. Install it to open your data. Nothing was changed. | `ErrorAlert` |
| The key or the data can't be opened | Este Mac no pudo abrir tus datos. No se borró nada. | This Mac couldn't open your data. Nothing was deleted. | `ErrorAlert` |
| The database doesn't open after an approval | No pudimos iniciar la app | We couldn't start the app | the start error, in the card's place, with "Reintentar", which asks again |

- **One text at a time.** A state's text or error takes the place of the line, never beside it. That place keeps room for two lines, so the button doesn't move between locked, asking and cancelled.
- macOS's own dialog gives the reason "abrir tus datos" ("open your data"), in the Mac's language (MASTER §9).

## Focus and reading aloud

- Focus goes to the button when the screen appears, and no answer moves it (MASTER §7.3 R4).
- After unlocking it returns to the element that had it, in a dialog too. If a save behind the lock closed its dialog, it goes where MASTER §7.3 R6 says; if the element is gone, to the page's title (R11).
- The button's description is the title and the line, read once on locking. Later states go in one `aria-live` region and errors in `ErrorAlert`, never both for the same text.

## What happens to the rest

- **Toasts:** closed on locking and not brought back, undo included. An error is kept, neither shown nor read aloud, and appears after unlocking.
- **Shortcuts:** none acts, Esc included: it would close a hidden dialog and lose its text.
- **Open lists and calendars** are closed on locking; macOS draws them above the page.
- **A save under way:** one that ended well closes its dialog with no message. One refused by the lock says so where its errors always go, after unlocking: "Mr Krabs se bloqueó antes de terminar. Intenta de nuevo." (en "Mr Krabs locked before finishing. Try again."), with what was typed still there.
- **After unlocking** everything on screen is read again, once. If the day changed meanwhile, for the new day.
- **Window title:** "Mr Krabs".
