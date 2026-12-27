import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

export type ChangelogEntry = {
  version: string
  date: string
  summary: string
  groups: { title: string; items: string[] }[]
}

const parseEntry = (section: string): ChangelogEntry | null => {
  const [heading = '', ...lines] = section.split('\n')
  const match = /^\[([\d.]+)\] - (\d{4}-\d{2}-\d{2})/.exec(heading)
  if (!match?.[1] || !match[2]) return null

  const entry: ChangelogEntry = { version: match[1], date: match[2], summary: '', groups: [] }
  for (const line of lines) {
    const group = entry.groups.at(-1)
    if (line.startsWith('### ')) entry.groups.push({ title: line.slice(4).trim(), items: [] })
    else if (line.startsWith('- ')) group?.items.push(line.slice(2).trim())
    else if (line.trim() && !group) entry.summary = `${entry.summary} ${line.trim()}`.trim()
  }
  return entry
}

/** Reads the app's own changelog at build time, so the page never has a second copy. */
export const readChangelog = async (): Promise<ChangelogEntry[]> => {
  const text = await readFile(join(process.cwd(), '..', 'CHANGELOG.md'), 'utf8')
  return text
    .replaceAll('\r\n', '\n')
    .split(/^## /m)
    .slice(1)
    .map(parseEntry)
    .filter((entry) => entry !== null)
}
