/** Text to search by: no accents and no case, ñ as n, as the rules match (reglas.md). Never shown. */
export const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase("es-CL");
