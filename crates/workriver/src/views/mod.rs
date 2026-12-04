//! `views` (code.md 4.3, page.md 21.2; owns nothing): what one view of the page reads from
//! several owners, assembled in one read view from their read functions, one answer. A view
//! asks `access` once per part of its response (page.md 21.2 rule 1).
//!
//! One line a view.
