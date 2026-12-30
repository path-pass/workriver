//! What is in the page's place, above the terminal's pane (client.md 2): the page service's page,
//! the settings, or nothing yet; and what is said of a page service that does not answer. The
//! decisions alone, with no window, no clock and no network of their own: lib.rs does what they say.
//!
//! The client asks the URL itself, every few seconds, and the page is loaded when it answers and
//! is not loaded. Once its document is there and its code ran the page is left alone: it recovers by
//! itself, and a service that does not answer is only said, in the client's own bar.

use std::time::{Duration, Instant, SystemTime};

use tauri::Url;

/// How long a load has to bring the page's document before an answer of the URL starts another
/// (wry gives no failure of a load) [two-way].
pub const LOAD_WITHIN: Duration = Duration::from_secs(10);

/// Why there is something to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The URL does not answer; since when, if it ever did: the time it last answered.
    Unreachable(Option<SystemTime>),
    /// The URL answers, and its page did not load.
    NotLoaded,
}

#[derive(Debug, Default)]
pub struct Place {
    url: Option<Url>,
    /// Counts the URLs set: an answer asked for under an older one says nothing of this one.
    set: u64,
    /// Counts the loads: a document of an older one is not the page.
    load: u64,
    /// When the load under way began.
    loading: Option<Instant>,
    /// The page's document is there.
    loaded: bool,
    /// Counts the documents that came: what one says of itself says nothing of the next.
    document: u64,
    /// The page's code ran in the document that is there.
    runs: bool,
    /// The user opened the settings over the page.
    opened: bool,
    /// The settings are shown because the page is not there, until it is.
    fallen: bool,
    trouble: Option<Trouble>,
    answered: Option<SystemTime>,
}

impl Place {
    /// The place of a client that starts with `url` kept: nothing is shown until it is known
    /// whether it answers.
    pub fn kept(url: Url) -> Place {
        Place { url: Some(url), ..Place::default() }
    }

    /// The user sets `url`: loaded once it answers, the same one too. The settings, where it was
    /// set, stay until its page is there. The number under which it is asked.
    pub fn set(&mut self, url: Url) -> u64 {
        *self = Place { url: Some(url), set: self.set + 1, load: self.load + 1, document: self.document, fallen: true, ..Place::default() };
        self.set
    }

    /// The number under which the URL is asked, when there is one.
    pub fn asking(&self) -> Option<u64> {
        self.url.is_some().then_some(self.set)
    }

    pub fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    pub fn is_set(&self, set: u64) -> bool {
        self.set == set
    }

    pub fn is_load(&self, load: u64) -> bool {
        self.load == load
    }

    /// The URL to ask under `set`: none once another is asked for.
    pub fn to_ask(&self, set: u64) -> Option<Url> {
        self.url.clone().filter(|_| self.is_set(set))
    }

    /// The URL to load as load `load`: none once another load began.
    pub fn to_load(&self, load: u64) -> Option<Url> {
        self.url.clone().filter(|_| self.is_load(load))
    }

    /// The URL asked under `set` answered, or did not. The number of the load to begin, if any:
    /// when the page is not there and no load of it is under way.
    pub fn answer(&mut self, set: u64, answers: bool, now: Instant, at: SystemTime) -> Option<u64> {
        if !self.is_set(set) {
            return None;
        }
        if !answers {
            self.trouble = Some(Trouble::Unreachable(self.answered));
            self.loading = None;
            self.fallen |= !self.loaded;
            return None;
        }
        self.answered = Some(at);
        if self.trouble != Some(Trouble::NotLoaded) {
            self.trouble = None;
        }
        if self.loaded {
            return None;
        }
        if let Some(from) = self.loading {
            if now.saturating_duration_since(from) < LOAD_WITHIN {
                return None;
            }
            self.trouble = Some(Trouble::NotLoaded);
            self.fallen = true;
        }
        self.loading = Some(now);
        self.load += 1;
        Some(self.load)
    }

    /// The document of load `load` is there (its first, or a later one of the page's own);
    /// whether that load is the current one.
    pub fn committed(&mut self, load: u64, at: SystemTime) -> bool {
        if !self.is_load(load) {
            return false;
        }
        (self.loaded, self.fallen, self.loading) = (true, false, None);
        (self.trouble, self.answered) = (None, Some(at));
        (self.document, self.runs) = (self.document + 1, false);
        true
    }

    /// The document to ask whether the page's code ran in it: the one there, until it did.
    pub fn to_ask_page(&self) -> Option<u64> {
        (self.loaded && !self.runs).then_some(self.document)
    }

    /// Document `document` says whether the page's code ran in it. When it never came, the page is
    /// not there and cannot recover by itself: the number of the load to begin. A page whose code ran
    /// is not asked again, whatever becomes of it.
    pub fn page_says(&mut self, document: u64, runs: bool, now: Instant) -> Option<u64> {
        if self.to_ask_page() != Some(document) {
            return None;
        }
        self.runs = runs;
        if runs {
            return None;
        }
        self.loaded = false;
        self.loading = Some(now);
        self.load += 1;
        Some(self.load)
    }

    /// The page was there and is gone: the process that ran it ended. The number under which its
    /// URL is asked anew, at once; none when no page was there.
    pub fn ended(&mut self) -> Option<u64> {
        if !self.loaded {
            return None;
        }
        self.loaded = false;
        self.set += 1;
        Some(self.set)
    }

    /// The menu's item: the settings open, or are left. Where they stand for want of a page it does
    /// nothing: they are not to stay over the page that comes.
    pub fn settings(&mut self) {
        self.opened = !self.opened && !self.shows_settings();
    }

    /// The settings are left for the page.
    pub fn leave(&mut self) {
        self.opened = false;
    }

    /// Whether the settings are what is seen: the user opened them, or there is no page to see.
    pub fn shows_settings(&self) -> bool {
        self.url.is_none() || self.opened || self.fallen
    }

    pub fn page_is_there(&self) -> bool {
        self.loaded
    }

    /// What the client's bar says: only while the page is there (client.md 2).
    pub fn said_in_bar(&self) -> Option<Trouble> {
        self.trouble.filter(|_| self.loaded)
    }

    /// What the settings say: why there is no page.
    pub fn said_in_settings(&self) -> Option<Trouble> {
        self.trouble.filter(|_| !self.loaded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    /// Seconds from a fixed moment, on both clocks.
    struct Clock(Instant, SystemTime);

    impl Clock {
        fn new() -> Clock {
            Clock(Instant::now(), SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000))
        }
        fn at(&self, s: u64) -> (Instant, SystemTime) {
            (self.0 + Duration::from_secs(s), self.1 + Duration::from_secs(s))
        }
    }

    /// A place whose URL is set and whose page is loaded at second 0.
    fn loaded(c: &Clock) -> (Place, u64, u64) {
        let mut p = Place::default();
        let set = p.set(url("http://127.0.0.1:1/"));
        let load = p.answer(set, true, c.at(0).0, c.at(0).1).expect("the first answer loads the page");
        assert!(p.committed(load, c.at(0).1));
        (p, set, load)
    }

    #[test]
    fn with_no_url_set_the_settings_are_shown_with_nothing_said() {
        let mut p = Place::default();
        assert!(p.shows_settings());
        assert_eq!((p.said_in_settings(), p.said_in_bar()), (None, None));
        // They cannot be left: there is nothing else to show.
        p.leave();
        p.settings();
        assert!(p.shows_settings());
    }

    #[test]
    fn a_kept_url_that_answers_is_loaded_with_no_settings_on_the_way() {
        let c = Clock::new();
        let mut p = Place::kept(url("http://127.0.0.1:1/"));
        assert!(!p.shows_settings(), "nothing is known yet");
        let load = p.answer(p.set, true, c.at(0).0, c.at(0).1).expect("a load");
        assert!(!p.shows_settings() && !p.page_is_there());
        assert!(p.committed(load, c.at(1).1));
        assert!(!p.shows_settings() && p.page_is_there());
    }

    #[test]
    fn a_url_that_does_not_answer_at_the_start_shows_the_settings_and_loads_when_it_does() {
        let c = Clock::new();
        let mut p = Place::kept(url("http://127.0.0.1:1/"));
        assert_eq!(p.answer(p.set, false, c.at(0).0, c.at(0).1), None);
        assert!(p.shows_settings());
        assert_eq!(p.said_in_settings(), Some(Trouble::Unreachable(None)), "it never answered: no time to say");
        assert_eq!(p.said_in_bar(), None, "said once, where the settings are");
        let load = p.answer(p.set, true, c.at(5).0, c.at(5).1).expect("it answers: loaded with no act of the user's");
        assert!(p.shows_settings(), "until the page is there, no empty window between");
        assert_eq!(p.said_in_settings(), None);
        assert!(p.committed(load, c.at(6).1));
        assert!(!p.shows_settings() && p.page_is_there());
    }

    #[test]
    fn a_loaded_page_is_neither_replaced_nor_loaded_again() {
        let c = Clock::new();
        let (mut p, set, load) = loaded(&c);
        for s in [5, 10, 15] {
            assert_eq!(p.answer(set, true, c.at(s).0, c.at(s).1), None);
        }
        assert_eq!(p.answer(set, false, c.at(20).0, c.at(20).1), None);
        assert_eq!(p.answer(set, false, c.at(25).0, c.at(25).1), None);
        assert_eq!(p.said_in_bar(), Some(Trouble::Unreachable(Some(c.at(15).1))), "since the time it last answered");
        assert_eq!(p.said_in_settings(), None);
        assert!(!p.shows_settings() && p.page_is_there());
        assert_eq!(p.answer(set, true, c.at(30).0, c.at(30).1), None, "it answers: the page recovers by itself");
        assert_eq!(p.said_in_bar(), None);
        assert!(p.is_load(load));
    }

    #[test]
    fn a_page_whose_code_never_came_is_loaded_again_and_one_that_ran_never() {
        let c = Clock::new();
        let (mut p, set, first) = loaded(&c);
        let document = p.to_ask_page().expect("nothing is known of its code yet");
        let second = p.page_says(document, false, c.at(5).0).expect("loaded again");
        assert!(second != first && !p.page_is_there());
        assert_eq!((p.shows_settings(), p.said_in_bar(), p.said_in_settings()), (false, None, None), "nothing to say yet");
        assert_eq!(p.page_says(document, false, c.at(5).0), None, "said once");
        // That load has its time, as any.
        assert_eq!(p.answer(set, true, c.at(10).0, c.at(10).1), None);
        assert!(!p.committed(first, c.at(11).1) && p.committed(second, c.at(11).1));
        let next = p.to_ask_page().unwrap();
        assert_eq!(p.page_says(document, false, c.at(12).0), None, "the document before says nothing of this one");
        assert_eq!(p.page_says(next, true, c.at(12).0), None);
        assert_eq!(p.to_ask_page(), None, "it ran: not asked again");
        assert_eq!(p.page_says(next, false, c.at(17).0), None, "nor believed");
        assert!(p.page_is_there());
        // A navigation of the page's own brings another document.
        assert!(p.committed(second, c.at(20).1));
        assert!(p.to_ask_page().is_some_and(|d| d != next));
        // So does another URL.
        let old = p.to_ask_page().unwrap();
        let set = p.set(url("https://other.example/"));
        assert_eq!(p.to_ask_page(), None, "no document yet");
        let load = p.answer(set, true, c.at(21).0, c.at(21).1).unwrap();
        assert!(p.committed(load, c.at(22).1));
        assert_eq!(p.page_says(old, false, c.at(22).0), None);
    }

    #[test]
    fn a_load_that_brings_no_page_is_said_and_tried_again_only_after_its_time() {
        let c = Clock::new();
        let mut p = Place::kept(url("http://127.0.0.1:1/"));
        let first = p.answer(p.set, true, c.at(0).0, c.at(0).1).unwrap();
        assert_eq!(p.answer(p.set, true, c.at(5).0, c.at(5).1), None, "a load under way is left its time");
        assert!(!p.shows_settings());
        let second = p.answer(p.set, true, c.at(10).0, c.at(10).1).expect("another try");
        assert!(p.shows_settings());
        assert_eq!(p.said_in_settings(), Some(Trouble::NotLoaded));
        assert!(!p.committed(first, c.at(11).1), "the document of a load given up is not the page");
        assert!(p.shows_settings());
        assert!(p.committed(second, c.at(12).1));
        assert!(!p.shows_settings());
        assert_eq!(p.said_in_bar(), None);
    }

    #[test]
    fn a_service_lost_during_a_load_is_loaded_at_its_next_answer() {
        let c = Clock::new();
        let mut p = Place::kept(url("http://127.0.0.1:1/"));
        p.answer(p.set, true, c.at(0).0, c.at(0).1).unwrap();
        assert_eq!(p.answer(p.set, false, c.at(5).0, c.at(5).1), None);
        assert_eq!(p.said_in_settings(), Some(Trouble::Unreachable(Some(c.at(0).1))));
        assert!(p.answer(p.set, true, c.at(6).0, c.at(6).1).is_some(), "not after the lost load's time");
    }

    #[test]
    fn the_settings_open_over_the_page_and_are_left_without_a_load() {
        let c = Clock::new();
        let (mut p, set, load) = loaded(&c);
        p.settings();
        assert!(p.shows_settings() && p.page_is_there());
        // What goes wrong meanwhile is said in the bar, and closes nothing.
        p.answer(set, false, c.at(5).0, c.at(5).1);
        assert_eq!((p.said_in_settings(), p.said_in_bar()), (None, Some(Trouble::Unreachable(Some(c.at(0).1)))));
        p.answer(set, true, c.at(10).0, c.at(10).1);
        // Nor does a navigation of the page's own, behind them.
        assert!(p.committed(load, c.at(11).1));
        assert!(p.shows_settings());
        p.leave();
        assert!(!p.shows_settings() && p.page_is_there() && p.is_load(load));
        // The menu's item leaves them too.
        p.settings();
        p.settings();
        assert!(!p.shows_settings());
    }

    /// The menu's item where the settings already stand for want of a page: they are not opened over
    /// the page that comes.
    #[test]
    fn the_menus_item_does_nothing_where_the_settings_already_stand() {
        let c = Clock::new();
        let mut p = Place::kept(url("http://127.0.0.1:1/"));
        // Before anything is known, it opens them.
        p.settings();
        assert!(p.shows_settings());
        p.settings();
        assert!(!p.shows_settings());
        p.answer(p.set, false, c.at(0).0, c.at(0).1);
        p.settings();
        let load = p.answer(p.set, true, c.at(5).0, c.at(5).1).unwrap();
        assert!(p.committed(load, c.at(5).1));
        assert!(!p.shows_settings());
    }

    #[test]
    fn another_url_is_loaded_from_the_settings_and_nothing_of_the_one_before_counts() {
        let c = Clock::new();
        let (mut p, old_set, old_load) = loaded(&c);
        p.settings();
        let set = p.set(url("https://other.example/"));
        assert!(!p.is_set(old_set) && p.is_set(set));
        assert!(p.shows_settings() && !p.page_is_there(), "the settings stay until the new page is there");
        assert_eq!(p.answer(old_set, true, c.at(5).0, c.at(5).1), None, "an answer of the old URL");
        assert_eq!(p.answer(old_set, false, c.at(5).0, c.at(5).1), None);
        assert_eq!(p.said_in_settings(), None);
        assert!(!p.committed(old_load, c.at(5).1), "a document of the old URL");
        p.answer(set, false, c.at(6).0, c.at(6).1);
        assert_eq!(p.said_in_settings(), Some(Trouble::Unreachable(None)), "the time is this URL's own");
        let load = p.answer(set, true, c.at(11).0, c.at(11).1).unwrap();
        assert!(p.committed(load, c.at(12).1));
        assert!(!p.shows_settings() && p.page_is_there());
    }

    #[test]
    fn setting_the_same_url_loads_it_anew() {
        let c = Clock::new();
        let (mut p, _, load) = loaded(&c);
        p.settings();
        let set = p.set(url("http://127.0.0.1:1/"));
        assert!(p.answer(set, true, c.at(1).0, c.at(1).1).is_some_and(|l| l != load));
    }

    #[test]
    fn a_page_whose_process_ended_is_loaded_again() {
        let c = Clock::new();
        let (mut p, old, _) = loaded(&c);
        let set = p.ended().expect("asked for at once, not at the next turn");
        assert!(!p.is_set(old));
        assert!(!p.page_is_there() && !p.shows_settings());
        assert!(p.answer(set, true, c.at(1).0, c.at(1).1).is_some());
        assert_eq!(p.ended(), None, "a load under way has its own time");
        // With the service away, the settings say so, with the time it last answered.
        let (mut p, _, _) = loaded(&c);
        let set = p.ended().unwrap();
        p.answer(set, false, c.at(1).0, c.at(1).1);
        assert!(p.shows_settings());
        assert_eq!(p.said_in_settings(), Some(Trouble::Unreachable(Some(c.at(0).1))));
    }
}
