// Wspólny kontekst linków: podpowiedzi [[...]] i otwieranie obiektów.
// Ustawiany w App.svelte, używany przez edytor i listy powiązań.
import { getContext, setContext } from "svelte";
import type { ObjectRef } from "./api";
import type { LinkItem } from "./wikilink";

export interface LinkContext {
  /** Podpowiedzi dla tekstu wpisanego po "[[". */
  items(query: string): Promise<LinkItem[]>;
  /** Otwiera cel linku: obiekt (slug) albo plik lub folder (ścieżka). */
  open(target: string): void;
  /** Otwiera konkretny obiekt (np. z listy "Wspomniane w"). */
  openRef(ref: ObjectRef): void;
  /** Aktualny projekt. */
  project(): string | null;
  /** Licznik zmian w vaulcie. */
  version(): number;
  /** Gdzie zapisywać wklejane zdjęcia (region otwartego modułu); null = nigdzie. */
  attachTarget(): { project: string; region: string } | null;
}

const KEY = Symbol("links");

export const setLinkContext = (ctx: LinkContext) => setContext(KEY, ctx);
export const getLinkContext = () => getContext<LinkContext | undefined>(KEY);
