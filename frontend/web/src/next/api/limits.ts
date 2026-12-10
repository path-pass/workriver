// What a post may carry (page.md 14.2), each named once: the page checks a post against them
// before sending it, and the service checks again (`http/answer.rs`: MOST_FILES, MOST_NAME,
// POST_BUDGET). Provisional until the user says the numbers.

/** The most files one post carries. */
export const MOST_FILES = 20

/** The longest name of a file, in bytes of UTF-8. */
export const MOST_NAME_BYTES = 255

/** The largest post, its whole body, in bytes: 32 MiB. */
export const MOST_POST_BYTES = 32 * 1024 * 1024
