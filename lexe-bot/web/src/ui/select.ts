/** A choice that a `Select` offers. */
export interface Option<T> {
  value: T;
  name: string;
  /** It shows, and may be the value, but can't be picked. */
  disabled?: boolean;
  /** The title it is listed under, with its neighbours of the same one. */
  group?: string;
}
