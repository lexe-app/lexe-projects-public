/**
 * Promises kept by key, at most `most`, the one asked for last kept longest.
 * One that fails is forgotten, so that asking again tries again.
 */
export class Kept<T> {
  readonly #kept = new Map<string, Promise<T>>();

  constructor(
    readonly most: number,
    readonly keep?: (value: T) => boolean,
  ) {}

  /** The promise kept for `key`, else the one `make` makes, kept. */
  get(key: string, make: () => Promise<T>): Promise<T> {
    const known = this.#kept.get(key);
    if (known) {
      this.#kept.delete(key);
      this.#kept.set(key, known);
      return known;
    }
    const made = make();
    this.set(key, made);
    return made;
  }

  /** Keeps `made` for `key`, in place of any kept. */
  set(key: string, made: Promise<T>): void {
    this.#kept.delete(key);
    this.#kept.set(key, made);
    const forget = () => {
      if (this.#kept.get(key) === made) this.#kept.delete(key);
    };
    made.then((value) => {
      if (this.keep && !this.keep(value)) forget();
    }, forget);
    for (const oldest of this.#kept.keys()) {
      if (this.#kept.size <= this.most) break;
      this.#kept.delete(oldest);
    }
  }

  clear(): void {
    this.#kept.clear();
  }
}
