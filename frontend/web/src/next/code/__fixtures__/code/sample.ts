// A small module.
import { readFile } from 'node:fs/promises'

export interface Item {
  id: number
  name: string
}

export async function load(path: string): Promise<Item[]> {
  const text = await readFile(path, 'utf8')
  return JSON.parse(text) as Item[]
}
