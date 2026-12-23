/** How many clicks on the version line open the Debug page. */
const CLICKS = 5;
/** The most time from the first of those clicks to the last, in ms. */
const WITHIN_MS = 2000;

/**
 * The version line's click handler, given each click's time in ms, which
 * calls `open` once five clicks land within two seconds.
 */
export function fiveClicks(open: () => void): (at: number) => void {
  let times: number[] = [];
  return (at) => {
    times = [...times, at].slice(-CLICKS);
    if (times.length === CLICKS && at - times[0] <= WITHIN_MS) {
      times = [];
      open();
    }
  };
}
