//! X-926 acceptance test: what a second copy of the app says before it closes. The texts are
//! DEC-972's, word for word; the language follows the Mac's (DEC-973). Written from the brief
//! before the code.

use mr_krabs_core::already_open_message;
use pretty_assertions::assert_eq;

#[test]
fn x926_the_message_is_the_approved_text_in_the_macs_language() {
    let shown = |language: Option<&str>| {
        let said = already_open_message(language);
        (said.title, said.message, said.button)
    };

    for english in ["en", "en-US"] {
        assert_eq!(
            shown(Some(english)),
            (
                "Mr Krabs is already open",
                "This copy will close to protect your data. Keep using the window you already have open.",
                "Close"
            ),
            "{english}"
        );
    }
    // Spanish for any other language, and when there is none to read.
    for other in [Some("es-CL"), Some("fr-FR"), None] {
        assert_eq!(
            shown(other),
            (
                "Mr Krabs ya está abierto",
                "Esta copia se va a cerrar para proteger tus datos. Sigue en la ventana que ya tienes abierta.",
                "Cerrar"
            ),
            "{other:?}"
        );
    }
}
