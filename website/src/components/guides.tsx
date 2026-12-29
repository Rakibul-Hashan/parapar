import type { FC, ReactNode } from 'react'
import { asset } from '@/lib/asset'
import { DOWNLOADS } from '@/config/site'
import { Clip } from './clip'
import { SectionHeading } from './section-heading'

type Step = { title: string; text: ReactNode }

const TWO_PCS: Step[] = [
  {
    title: 'Install Parapar on both PCs',
    text: 'Open Parapar-Setup.exe once on each PC. It installs without administrator rights and updates itself from then on. If Windows Firewall asks, allow private networks.',
  },
  { title: 'Click Connect', text: 'The other PC is in the list under On this network. It now shows a PIN.' },
  { title: 'Type the PIN', text: 'You need it only this once. The PCs find each other from then on.' },
  { title: 'Arrange and cross', text: 'Drag the screens to match your desk, then push the pointer past the edge.' },
]

const PHONE: Step[] = [
  {
    title: 'Install the app',
    text: 'Download the APK on the phone and open it. Android asks whether to allow apps from your browser.',
  },
  { title: 'Use the same Wi-Fi', text: 'Open Parapar on the PC and on the phone. The phone lists your PCs.' },
  { title: 'Tap your PC and type the PIN', text: 'The PC shows it. Next time the phone is already known.' },
  {
    title: 'Choose a direction',
    text: 'Show on PC opens the phone in a window. Android asks every time before an app may show the screen, so allow it. Control PC brings the desktop to the phone.',
  },
  {
    title: 'Only if you want: control the phone from the PC',
    text: (
      <>
        Install{' '}
        <a className="text-ink underline underline-offset-4" href={DOWNLOADS.androidControl.url}>
          the app with control
        </a>{' '}
        over the first one and turn on Parapar control. It needs Android’s accessibility permission, so Google Play
        Protect may refuse to install it.
      </>
    ),
  },
]

const MONITOR: Step[] = [
  { title: 'Connect both PCs', text: 'As above, with the PIN.' },
  {
    title: 'Click Install on the Extend page',
    text: 'Windows needs a display driver for this. It is open source, signed by SignPath Foundation, and can be removed on the same page.',
  },
  {
    title: 'Click Extend next to the other PC',
    text: 'Its screen joins your desktop. Press Esc there, or Stop here, to end it. Duplicate works without the driver.',
  },
]

const SHORTCUTS = [
  { key: 'Arrow key', action: 'Go to the computer on that side' },
  { key: 'Backspace', action: 'Come back to this computer' },
  { key: 'L', action: 'Pause or resume switching' },
] as const

type GuideProps = { title: string; steps: Step[]; children: ReactNode }

const Guide: FC<GuideProps> = ({ title, steps, children }) => {
  return (
    <article className="grid grid-cols-1 items-start gap-8 border-t border-ink/15 pt-8 lg:grid-cols-2 lg:gap-14">
      <div>
        <h3 className="text-3xl">{title}</h3>
        <ol className="mt-7 grid gap-6">
          {steps.map((step, index) => (
            <li key={step.title} className="grid grid-cols-[2.75rem_1fr] gap-4">
              <span className="grid size-11 place-items-center rounded-full bg-surface text-lg font-medium tabular-nums">
                {index + 1}
              </span>
              <div>
                <h4 className="pt-1.5 text-xl font-medium">{step.title}</h4>
                <p className="mt-1 text-lg leading-snug text-muted">{step.text}</p>
              </div>
            </li>
          ))}
        </ol>
      </div>
      {children}
    </article>
  )
}

const PICTURE = 'h-auto w-full rounded-2xl outline-1 -outline-offset-1 outline-black/10'

export const Guides: FC = () => {
  return (
    <section id="set-up">
      <SectionHeading title="Set it up in a few minutes">
        No account and no server. Your devices only need to be on the same network.
      </SectionHeading>
      <div className="grid grid-cols-1 gap-14">
        <Guide title="Two PCs" steps={TWO_PCS}>
          <Clip
            name="pair"
            description="The first PC asks for the PIN that the second one shows. After typing it, both say Connected."
            width={1614}
            height={480}
            className="overflow-hidden rounded-2xl"
          />
        </Guide>
        <Guide title="An Android phone" steps={PHONE}>
          <div className="grid grid-cols-[1fr_1.9fr] items-center gap-4">
            <img
              src={asset('/media/phone-app.webp')}
              alt="The Android app with the buttons Show on PC and Control PC"
              width={720}
              height={1520}
              loading="lazy"
              className={PICTURE}
            />
            <img
              src={asset('/media/phone-control.webp')}
              alt="The desktop of the PC on the phone, held sideways"
              width={1520}
              height={720}
              loading="lazy"
              className={PICTURE}
            />
          </div>
        </Guide>
        <Guide title="Another PC as a monitor" steps={MONITOR}>
          <img
            src={asset('/media/app-extend.webp')}
            alt="The Extend page with the buttons Install, Duplicate and Extend"
            width={1078}
            height={738}
            loading="lazy"
            className={PICTURE}
          />
        </Guide>
        <article className="grid gap-8 border-t border-ink/15 pt-8 lg:grid-cols-2 lg:gap-14">
          <div>
            <h3 className="text-3xl">Keyboard shortcuts</h3>
            <p className="mt-3 text-lg text-muted">Hold Ctrl, Alt and Shift, then press one of these.</p>
          </div>
          <dl className="grid content-start gap-3">
            {SHORTCUTS.map(({ key, action }) => (
              <div key={key} className="grid grid-cols-[8rem_1fr] items-center gap-5 text-lg">
                <dt className="rounded-full bg-surface px-4 py-2 text-center font-medium">{key}</dt>
                <dd className="text-muted">{action}</dd>
              </div>
            ))}
          </dl>
        </article>
      </div>
    </section>
  )
}
