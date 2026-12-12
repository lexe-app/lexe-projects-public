/**
 * For a form that hides while the core works on what it sent, which takes
 * focus with it: once the work ends, focuses what the core's error is about,
 * the form's first field marked invalid, else its alert. Call as a component
 * starts.
 */
export function refocusAfterWork(
  working: () => boolean,
  form: () => HTMLFormElement | undefined,
) {
  let worked = false;
  $effect(() => {
    if (working()) {
      worked = true;
    } else if (worked) {
      worked = false;
      const error = '[aria-invalid="true"], [role="alert"]';
      form()?.querySelector<HTMLElement>(error)?.focus();
    }
  });
}
