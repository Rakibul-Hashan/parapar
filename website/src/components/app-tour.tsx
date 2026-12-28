'use client'

import { useId, useRef, useState, type FC, type KeyboardEvent } from 'react'
import { asset } from '@/lib/asset'
import { button } from './button.styles'
import { SectionHeading } from './section-heading'

const PAGES = [
  {
    id: 'computers',
    label: 'Computers',
    points: [
      'All your screens on one plan, with several monitors per PC',
      'PCs with Parapar appear by themselves and connect with a 6-digit PIN',
      'Lists every device on your network: PCs, MacBooks, phones, TVs, printers',
      'Shows how fast each PC answers',
    ],
  },
  {
    id: 'extend',
    label: 'Extend',
    points: [
      'Extend: another PC becomes an additional monitor',
      'Duplicate: another PC shows the same picture, without a driver',
      'Only the parts that change are sent',
      'Press Esc on the borrowed PC to stop',
    ],
  },
  {
    id: 'phone',
    label: 'Phone',
    points: [
      'Android phone in a window on the PC, without any security setting',
      'With the control version of the app: click and type on the phone, paste with Ctrl+V',
      'Open the phone from the PC while it lies in another room, after one setting on the phone',
      'The PC’s desktop on the phone, with touch gestures and the phone’s keyboard',
      'One switch keeps phones out',
    ],
  },
  {
    id: 'switching',
    label: 'Switching',
    points: [
      'Wait at the edge, or cross only while a key is held',
      'Leaves corners and full-screen apps alone',
      'Go around: past the last screen you are back at the first',
      'Keyboard shortcuts to jump, return or pause',
    ],
  },
  {
    id: 'clipboard',
    label: 'Clipboard',
    points: [
      'Text, formatted text and pictures',
      'Files and folders, copied in Explorer and pasted on the other PC',
      'A size limit from you, 200 MB at first',
      'Private entries of password managers stay where they are',
    ],
  },
  {
    id: 'mouse',
    label: 'Mouse & display',
    points: [
      'Its own pointer and scroll speed on other PCs',
      'Reversed scrolling',
      'Darkens the screens you are not using',
    ],
  },
  {
    id: 'general',
    label: 'General',
    points: [
      'Starts with Windows, quietly in the notification area',
      'Light, dark, or as Windows is set',
      'Can run as administrator to control such programs',
      'Leave the group, and the other computers can no longer connect',
    ],
  },
  {
    id: 'new',
    label: 'What’s new',
    points: [
      'Finds and installs new versions by itself',
      'Accepts only versions with the right signature',
      'The restart waits until nobody uses the PC',
      'Every change of every version, also without internet',
    ],
  },
] as const

type PageId = (typeof PAGES)[number]['id']

export const AppTour: FC = () => {
  const [open, setOpen] = useState<PageId>('computers')
  const tabs = useRef<HTMLDivElement>(null)
  const id = useId()
  const page = PAGES.find((candidate) => candidate.id === open) ?? PAGES[0]

  const moveWithArrows = (event: KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key]
    if (!step) return
    const index = (PAGES.indexOf(page) + step + PAGES.length) % PAGES.length
    setOpen(PAGES[index]?.id ?? open)
    tabs.current?.querySelectorAll('button')[index]?.focus()
  }

  return (
    <section id="tour">
      <SectionHeading title="Look around the app">
        Everything Parapar can do, page by page, as it looks on your PC.
      </SectionHeading>
      <div className="squircle-panel bg-panel p-4 ring-1 ring-white/60 ring-inset sm:p-7">
        <div
          ref={tabs}
          role="tablist"
          aria-label="Pages of the app"
          onKeyDown={moveWithArrows}
          className="flex gap-2 overflow-x-auto p-1 [scrollbar-width:none]"
        >
          {PAGES.map(({ id: pageId, label }) => (
            <button
              key={pageId}
              type="button"
              role="tab"
              aria-selected={pageId === open}
              aria-controls={id}
              tabIndex={pageId === open ? 0 : -1}
              onClick={() => setOpen(pageId)}
              className={button({ intent: pageId === open ? 'ink' : 'quiet', class: 'shrink-0' })}
            >
              {label}
            </button>
          ))}
        </div>
        <div id={id} role="tabpanel" aria-label={page.label} className="mt-6 grid grid-cols-1 items-start gap-7 lg:grid-cols-[minmax(0,1fr)_19rem]">
          <img
            src={asset(`/media/app-${page.id}.webp`)}
            alt={`The ${page.label} page of Parapar`}
            width={1078}
            height={738}
            className="h-auto w-full rounded-2xl outline-1 -outline-offset-1 outline-black/10"
          />
          <ul className="grid gap-4 text-lg leading-snug lg:pt-4">
            {page.points.map((point) => (
              <li key={point} className="border-b border-line pb-4 last:border-0">
                {point}
              </li>
            ))}
          </ul>
        </div>
      </div>
    </section>
  )
}
