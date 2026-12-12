/**
 * A page that opens outside the app, in a tab of its own, whose URL comes
 * after the click that asks for it: Stripe's, or a provider's sign-in. A
 * browser lets a click open a tab, but not the answer that comes after it,
 * so the click opens a blank tab, which is pointed at the URL once it comes.
 */

/** A blank tab for a page to come, opened on a click. */
export class BlankTab {
  #tab: Window | null = null;

  constructor(
    /** Opens a tab at a URL, or null if the browser blocks it. */
    private readonly open: (url: string) => Window | null = (url) =>
      window.open(url, "_blank"),
  ) {}

  /** On the click that asks for a page: a blank tab, unless one is blocked. */
  start(): void {
    this.drop();
    const tab = this.open("about:blank");
    // The page gets no hold on this one.
    if (tab) tab.opener = null;
    this.#tab = tab;
  }

  /** Points the blank tab at `url`, once; false without one to point. */
  go(url: string): boolean {
    const tab = this.#tab;
    this.#tab = null;
    if (!tab || tab.closed) return false;
    tab.location.href = url;
    return true;
  }

  /** Closes a blank tab whose page won't come. */
  drop(): void {
    if (this.#tab && !this.#tab.closed) this.#tab.close();
    this.#tab = null;
  }
}
