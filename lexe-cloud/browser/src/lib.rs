//! Drives the browser of a computer, Brave or another Chromium, over its
//! DevTools protocol.
//!
//! lexe.bot's `lexebot` drives its homes' browsers with this crate, and the
//! browser service in `lexe-cloud-client` drives a desktop's, for the CLI.
//! lexebot relies on these promises. Each names the tests that hold it, or
//! says that none does:
//!
//! - No log line carries a page's address, title or text, anything typed, a
//!   file's name or a DevTools endpoint's id
//!   (`driver::test::no_log_line_carries_a_pages_or_a_persons_words`). A
//!   refusal's `Debug` leaves out the page's words
//!   (`driver::test::a_refusals_debug_leaves_out_the_pages_words`).
//! - A password field's value is never read, but by the steps of `raw-page`
//!   (below) (`page::test::a_passwords_value_never_shows`,
//!   `page::test::a_password_field_made_plain_stays_hidden`).
//! - A hostile page can make no step panic, hang or grow without bound. No test
//!   gives a step a page made to break it; the bounds each have one:
//!   `cdp::test::an_unanswered_command_times_out`,
//!   `cdp::test::a_dead_stream_ends_every_wait`,
//!   `cdp::test::a_too_large_answer_fails_its_command`,
//!   `cdp::test::a_long_event_is_dropped_but_a_dialogs`,
//!   `cdp::test::a_crashed_targets_commands_fail_at_once`,
//!   `page::test::a_frame_too_large_to_read_says_so`,
//!   `page::test::a_long_run_is_cut_into_lines`,
//!   `page::test::a_deep_page_is_read_to_a_depth`,
//!   `driver::test::a_kept_file_not_as_written_is_none`,
//!   `driver::test::a_page_that_crashes_as_it_is_read_says_so`,
//!   `driver::test::a_crashed_tab_says_so_until_it_goes_elsewhere`,
//!   `driver::test::a_page_that_crashes_as_it_loads_ends_the_wait`,
//!   `driver::test::a_frame_whose_process_crashes_is_left_unread`,
//!   `driver::test::a_page_of_too_many_nodes_isnt_asked_for_its_tree`,
//!   `driver::test::a_frame_of_too_many_nodes_shows_as_too_large`,
//!   `driver::test::a_browser_that_wont_count_is_read_as_before`,
//!   `driver::test::a_tab_the_browser_wont_close_fails_the_forgetting`,
//!   `driver::live::test::a_frame_too_large_lowers_its_quality_then_its_width`
//!   and `driver::live::test::input_is_bounded`. A page that crashes its tab,
//!   as one does that runs the computer out of memory, fails the step that met
//!   it at once, in words that say so, and then each read, and each act but a
//!   reload or a step back, until the tab goes elsewhere. A tab whose page has
//!   no process when a call first attaches to it, as one the browser restored
//!   and has yet to load, is brought to the front and waited for, for
//!   [`driver::Driver::RELOADING`] at most
//!   (`driver::test::a_restored_tab_not_yet_loaded_is_waited_for`). One that
//!   crashed before stays so: the call then fails in the words of a crash, and
//!   the tab is closed, so that its session's next call opens a tab anew
//!   (`driver::test::a_tab_that_crashed_before_says_so_once_and_is_closed`,
//!   `driver::test::a_crashed_only_tab_is_closed_and_the_browser_runs_on`). An
//!   upload whose click crashed its tab still waits a command's whole time. A
//!   page whose process holds over 400,000 DOM nodes is never asked for its
//!   tree: the browser would build it whole, in memory enough to crash the tab,
//!   before any bound here could refuse it.
//! - A frame of the live view is never stored, logged or given to a model. No
//!   test holds it.
//! - What a person types or clicks in the view is never logged
//!   (`driver::test::no_log_line_carries_a_pages_or_a_persons_words`), never
//!   given to a model and held no longer than it takes to send. No test holds
//!   those two.
//! - While a person has the computer's screen in hand
//!   ([`driver::Driver::hold_screen`]), no call begins, even one that waited
//!   its turn for the driver's lock as the screen was taken: each waits, says
//!   so once and shows as waiting in the live view
//!   (`driver::live::test::a_call_waits_while_the_screen_is_held_until_its_time`,
//!   `driver::live::test::a_call_queued_as_the_screen_is_taken_waits_for_the_hold`,
//!   `driver::live::test::a_call_that_waits_for_the_screen_then_a_hand_says_so_once`).
//!   `has_tab`, the live view and a hand on a tab don't wait
//!   (`driver::live::test::has_tab_the_view_and_a_hand_dont_wait_for_the_screen`,
//!   `driver::test::forgetting_doesnt_wait_for_a_person`).
//!   A call under way as the screen is taken runs to its end
//!   (`driver::live::test::a_call_under_way_as_the_screen_is_taken_ends`). The
//!   hold ends by itself at its time, with no further word of its caller's, or
//!   as its caller lets go
//!   (`driver::live::test::a_call_waits_while_the_screen_is_held_until_its_time`,
//!   `driver::live::test::a_release_of_the_screen_lets_a_waiting_call_go_at_once`).
//!   After it, every tab's references are stale until its page is read again,
//!   whichever session's tab it is and whether or not a call waited
//!   (`driver::live::test::references_go_stale_after_a_hold_of_the_screen`),
//!   and so are those of a read that ended during the hold
//!   (`driver::live::test::a_read_that_ends_while_the_screen_is_held_goes_stale`).
//!   The browser isn't closed for idleness while the screen is held; its idle
//!   time counts from the hold's end
//!   (`driver::live::test::a_held_screen_keeps_the_browser_open`).
//! - The picture a click takes to wait for a frame (`Page.captureScreenshot` in
//!   [`driver::act`]) is received whole, in the browser's answer, and dropped
//!   as the click goes on, without being decoded or looked at. It is never
//!   logged (`driver::test::no_log_line_carries_a_pages_or_a_persons_words`),
//!   stored or given to a model; no test holds those two.
//! - A [`Guarded`](driver::act::Guarded) text goes, in one insertion, only into
//!   a field the caller's check ([`driver::act::Admit`]) admits: the check
//!   admits the tab's page and the field's frame first, and once the field is
//!   clicked, and again after its select-all, the field must still hold the
//!   focus, in that frame, and the check must still admit that frame and the
//!   tab's page, at the address its main frame has then
//!   (`driver::test::a_secret_isnt_typed_once_the_page_moves_elsewhere`). A
//!   refusal types none of it, and no error, log line or `Debug` carries it
//!   (`driver::test::no_log_line_carries_a_pages_or_a_persons_words`; it has no
//!   `Debug`). Before the first checks pass, the act sends the page no input,
//!   and neither scrolls to nor focuses its field. A page refused at a later
//!   check has seen its field scrolled to, clicked and focused, and, at the
//!   second, the select-all's keys, but nothing of the text. lexebot's tests
//!   `browser::act::test::a_secret_goes_only_to_its_sites`,
//!   `browser::act::test::a_moved_cursor_gets_nothing` and
//!   `browser::act::test::a_secret_is_typed_by_its_name` hold the rest.
//! - The driver adds a [`Guarded`](driver::act::Guarded) text to no answer but
//!   those of the steps of `raw-page` (below). Its field is marked before the
//!   text goes in, and from then on, while the tab lives, reads as a password
//!   field in that act's answer and every later one: what the field holds, as
//!   typed or as the page changed it, never shows as its value, and, if 4
//!   characters or more, shows as `•••` in each name in the field's frame
//!   (`driver::test::a_field_a_secret_went_into_reads_as_a_password_field`,
//!   `driver::test::a_hidden_field_stays_hidden_in_its_tab`,
//!   `driver::test::a_hidden_value_shows_as_dots_in_names`,
//!   `page::test::a_field_a_secret_went_into_is_hidden_in_its_frame`). That
//!   value is read for this alone and kept no longer than the read or the act
//!   that read it, which no test holds, and no log line carries it
//!   (`driver::test::no_log_line_carries_a_pages_or_a_persons_words`). A tab
//!   marks 100 fields at most, past which nothing is typed
//!   (`driver::test::a_secret_past_the_hidden_fields_cap_isnt_typed`). This
//!   hides what the field holds, not wherever the page or the browser moves it.
//!   No drag starts on such a field, or on a password field: it is refused
//!   before the page gets any input
//!   (`driver::act::test::a_drag_never_starts_on_a_hidden_field`). These may
//!   still show it: a copy the page makes, in its text or another field; the
//!   next page's address, where a form puts its fields; a name in another
//!   frame; and, under 4 characters, any name. And the marks are a
//!   connection's: one new to a browser that ran on, as after the computer
//!   slept or lexebot restarted, has none, and a browser that restarts and
//!   restores its session fills the fields again, as new ones.
//! - [`driver::Driver::forget`] closes a session's tab for good, as for a chat
//!   that was deleted, and the file of tabs then names neither the session nor
//!   its page's address
//!   (`driver::test::forgetting_closes_the_sessions_tab_and_keeps_the_others`,
//!   `driver::test::a_forgotten_tab_stays_kept_until_the_browser_saved_its_session`,
//!   `driver::test::forgetting_a_session_whose_tab_went_takes_it_out_of_the_file`).
//!   It never starts the browser
//!   (`driver::test::forgetting_never_starts_the_browser`). With the browser
//!   away, or killed before it saved its session without the tab, the file
//!   names the tab's target and its page's address, without the session, until
//!   a browser is there again and the driver has closed the tab, before any
//!   call uses it
//!   (`driver::test::a_browser_killed_as_it_forgets_closes_the_tab_at_its_next_start`,
//!   `driver::test::a_forgotten_tab_closed_at_a_start_leaves_the_file_at_once`).
//!   What it leaves is said at the call.
//! - The file of tabs ([`driver::Config::tabs_file`]) is untrusted: the agent's
//!   shell can write it. 64 KiB of it at most is read, and it is refused whole
//!   if larger, if it doesn't parse, or if the driver couldn't have written it;
//!   reading it can't panic, by the code
//!   (`driver::test::a_kept_file_not_as_written_is_none`,
//!   `driver::test::a_session_of_any_length_to_64_bytes_comes_back`). An
//!   address in it counts only if it is a web address of 2 KiB at most, and
//!   only to find, among the tabs a browser restored as it started, one at the
//!   same address; the driver never goes to it
//!   (`driver::test::a_new_driver_gives_each_session_its_tab_back`,
//!   `driver::test::a_browser_that_lists_its_restored_tabs_late_gives_them_back`,
//!   `driver::test::a_forgotten_tab_is_closed_as_the_browser_starts_again`,
//!   `driver::test::a_tab_to_close_restored_late_is_closed_at_the_start`; no
//!   test holds the last). An address in it that no restored tab is at holds up
//!   one start of the browser, for [`driver::Driver::RESTORING`] at most
//!   (`driver::test::a_kept_address_that_never_comes_back_holds_one_start`,
//!   `driver::test::the_live_views_start_drops_a_lost_tab_from_the_file`). On
//!   attaching to the browser that ran on, a target in it comes back only as a
//!   tab at a web address or a blank one
//!   (`driver::test::a_kept_tab_not_at_a_web_address_isnt_given_back`,
//!   `driver::test::a_forgotten_tab_is_closed_as_a_new_driver_attaches`). The
//!   shell may still swap which session has which of those tabs. The file also
//!   names tabs to close, no more than the browser keeps tabs, none a session's
//!   in it (`driver::test::a_kept_file_not_as_written_is_none`). Each is closed
//!   once: by its target, whatever its page, on attaching to the browser that
//!   ran on, or else by its address, among the tabs a started browser restored
//!   that no session took back. So the shell can have the driver close that
//!   many of the browser's tabs, another session's among them.
//! - The steps of the feature `raw-page` read the page as it is, beyond a
//!   read's lines: a picture of it (`Driver::screenshot`), what a script of the
//!   caller's gives in it (`Driver::eval`), and whether a selector matches in
//!   it (`Driver::selects`). They reach what the lines leave out, a password
//!   field's value and a `Guarded` text in its field among it. No crate that a
//!   released `lexebot` is built with turns the feature on: only the CLI's
//!   service, `lexe-cloud-client`, does. No crate depends on that but the root
//!   workspace's `lexe-cloud/backend`, which shares its code, and no crate of
//!   lexe.bot's reaches it, by any path, but through that one: lexe.bot's
//!   backend, in its tests, and its end-to-end tests, which build a `lexebot`
//!   with the feature on. A released `lexebot` is built as that package alone,
//!   so it contains none of these steps, and lexe.bot's source names none
//!   (`test::raw_page_is_the_clis_alone`, `test::raw_page_holes_are_found`). A
//!   build of a whole workspace turns the feature on for each crate in it. What
//!   they give goes to the caller alone: no log line carries it
//!   (`driver::raw::test::no_log_line_carries_what_a_raw_step_reads`), and no
//!   file is written of it, by the code.
//!
//! A change that touches one of these needs lexe.bot's reading.
//!
//! - [`driver`]: opens, reads and acts on the page of each session's tab, and
//!   shows a person a tab to watch and take ([`driver::live`]).
//! - [`page`]: a page's text, as a read takes it.
//! - [`machine`]: the computer the browser runs on, which the caller gives.
//! - `fake` (feature `test-utils`): a browser and a computer for tests.

mod cdp;
pub mod driver;
#[cfg(any(test, feature = "test-utils"))]
pub mod fake;
pub mod machine;
pub mod page;
#[cfg(test)]
mod test;
