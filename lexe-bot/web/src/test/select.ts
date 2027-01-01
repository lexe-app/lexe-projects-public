/** Using a page's `Select`s in a test, as a person would. */

/** An element's words, each run of white space one space. */
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/**
 * The selects in `root()`, each named by its label. `flushSync` is that of
 * the Svelte the page runs on.
 */
export function selects(root: () => ParentNode, flushSync: () => void) {
  /** The button that the label `label` names. */
  const box = (label: string) => {
    const labels = root().querySelectorAll<HTMLLabelElement>("label[for]");
    const found = [...labels].find((l) => words(l) === label);
    const button =
      found &&
      root().querySelector<HTMLButtonElement>(`button[id="${found.htmlFor}"]`);
    if (!button) throw new Error(`No select labelled ${label}`);
    return button;
  };
  const rows = () => [
    ...root().querySelectorAll<HTMLButtonElement>("[role=menuitemradio]"),
  ];
  /** Opens the select `label` names, or closes it. */
  const press = (label: string) => {
    box(label).click();
    flushSync();
  };
  /** What the select `label` names shows as chosen. */
  const shows = (label: string) => words(box(label));
  /**
   * What the select `label` names offers: its rows, or the `first` of them,
   * the one checked, and the titles they are under.
   */
  const offers = (label: string, first?: number) => {
    press(label);
    const names = rows().slice(0, first).map(words);
    const checked = rows()
      .filter((row) => row.getAttribute("aria-checked") === "true")
      .map(words);
    const groups = [...root().querySelectorAll("[role=menu] legend")];
    press(label);
    return { names, checked, groups: groups.map(words) };
  };
  /** Picks `option`, by its words, in the select `label` names. */
  const pick = (label: string, option: string) => {
    press(label);
    const row = rows().find((row) => words(row) === option);
    if (!row) throw new Error(`No row ${option} under ${label}`);
    row.click();
    flushSync();
  };
  return { box, rows, press, shows, offers, pick };
}
