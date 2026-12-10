/* Counts the words of a text. */
export function count(text) {
  return text.split(/\s+/).filter(Boolean).length
}
const limit = 10
