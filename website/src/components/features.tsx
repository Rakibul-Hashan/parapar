import type { FC } from 'react'
import { Clip } from './clip'
import { Grainy, type Hue } from './grainy'
import { LineArt, type Art } from './line-art'
import { SectionHeading } from './section-heading'

type Feature = {
  hue: Hue
  art: Art
  title: string
  text: string
  clip: { name: string; description: string; width: number; height: number }
}

const FEATURES: Feature[] = [
  {
    hue: 'amber',
    art: 'rings',
    title: 'Push past the edge',
    text: 'Move the pointer off one screen and it appears on the next. The keyboard goes with it, so you type wherever the pointer is.',
    clip: {
      name: 'cross',
      description:
        'Two desktops side by side. The pointer leaves the first one on the right, arrives on the second, and the same keyboard types there.',
      width: 1614,
      height: 430,
    },
  },
  {
    hue: 'teal',
    art: 'sunrise',
    title: 'Copy here, paste there',
    text: 'Text, formatted text, pictures, files and folders, up to a size you choose. What a password manager marks as private is never sent.',
    clip: {
      name: 'clip',
      description: 'A line of text is copied on the first desktop and pasted into a document on the second.',
      width: 1614,
      height: 430,
    },
  },
  {
    hue: 'coral',
    art: 'chain',
    title: 'Set up like your desk',
    text: 'Drag the screens to where they really stand. They snap together, and the pointer crosses wherever they touch.',
    clip: {
      name: 'arrange',
      description: 'In the Parapar window, the laptop is dragged from the left of the desk PC to its right.',
      width: 1200,
      height: 644,
    },
  },
  {
    hue: 'violet',
    art: 'fans',
    title: 'Borrow a screen',
    text: 'Duplicate shows this desktop on another PC. Extend turns that PC into an additional monitor, using an open source display driver.',
    clip: {
      name: 'dup',
      description: 'After a click on Duplicate, the second PC shows everything that happens on the first.',
      width: 1614,
      height: 488,
    },
  },
  {
    hue: 'pink',
    art: 'rings',
    title: 'Your phone joins in',
    text: 'See an Android phone in a window on the PC, or hold the PC’s desktop in your hand: tap to click, two fingers to scroll.',
    clip: {
      name: 'phone',
      description: 'The screen of an Android phone in a window on the PC.',
      width: 1200,
      height: 876,
    },
  },
]

export const Features: FC = () => {
  return (
    <section id="features">
      <SectionHeading title="What it does">
        Every recording here is the real app, running on two test PCs and a test phone. Waiting times are cut.
      </SectionHeading>
      <div className="grid grid-cols-1 gap-5">
        {FEATURES.map(({ hue, art, title, text, clip }) => (
          <article key={title} className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,1fr)_20rem]">
            <div className="squircle-panel grid grid-cols-1 content-center bg-panel p-3 ring-1 ring-white/60 ring-inset sm:p-5">
              <Clip {...clip} className="overflow-hidden rounded-2xl" />
            </div>
            <Grainy hue={hue} className="squircle-panel flex min-h-90 flex-col justify-end p-7">
              <LineArt art={art} className="absolute inset-x-0 top-10 mx-auto w-56" />
              <h3 className="text-3xl">{title}</h3>
              <p className="mt-3 text-lg leading-snug">{text}</p>
            </Grainy>
          </article>
        ))}
      </div>
    </section>
  )
}
