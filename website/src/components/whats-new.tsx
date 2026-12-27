import type { FC } from 'react'
import { RELEASES_URL } from '@/config/site'
import { readChangelog, type ChangelogEntry } from '@/lib/changelog'
import { button } from './button.styles'
import { Disclosure } from './disclosure'
import { SectionHeading } from './section-heading'

const SHOWN_VERSIONS = 4

const formatDate = (date: string) =>
  new Intl.DateTimeFormat('en', { dateStyle: 'long', timeZone: 'UTC' }).format(new Date(date))

const Version: FC<{ entry: ChangelogEntry; isOpen: boolean }> = ({ entry, isOpen }) => {
  return (
    <Disclosure
      isOpen={isOpen}
      title={
        <span className="flex flex-wrap items-baseline gap-x-4 tabular-nums">
          {entry.version}
          <time dateTime={entry.date} className="text-base font-normal text-muted">
            {formatDate(entry.date)}
          </time>
        </span>
      }
    >
      <p className="text-ink">{entry.summary}</p>
      {entry.groups.map(({ title, items }) => (
        <div key={title} className="mt-5">
          <h3 className="font-medium text-ink">{title}</h3>
          <ul className="mt-2 grid list-disc gap-2 pl-5">
            {items.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </div>
      ))}
    </Disclosure>
  )
}

export const WhatsNew: FC = async () => {
  const entries = await readChangelog()
  return (
    <section id="new">
      <SectionHeading title="What’s new" />
      <div className="grid gap-3">
        {entries.slice(0, SHOWN_VERSIONS).map((entry, index) => (
          <Version key={entry.version} entry={entry} isOpen={index === 0} />
        ))}
      </div>
      <a href={RELEASES_URL} className={button({ intent: 'soft', class: 'mt-6' })}>
        All versions on GitHub
      </a>
    </section>
  )
}
