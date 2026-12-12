/**
 * Pins the browser's language, which dates and times follow, to en-US, as
 * the tests' words are, whatever the machine running them says. A test of
 * another language stubs `navigator` for itself.
 */

Object.defineProperty(navigator, "language", {
  value: "en-US",
  configurable: true,
});
