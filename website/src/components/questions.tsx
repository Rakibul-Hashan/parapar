import type { FC } from 'react'
import { Disclosure } from './disclosure'
import { SectionHeading } from './section-heading'

const QUESTIONS = [
  {
    question: 'Windows says it protected my PC. Is that normal?',
    answer:
      'Yes, for now. Parapar is not code-signed yet, so SmartScreen does not know it. Click More info, then Run anyway. The source code and the build are public on GitHub.',
  },
  {
    question: 'Android says “Restricted setting”. What now?',
    answer:
      'This concerns only the app with control. Close the message, tap App info in Parapar, then the three dots at the top, then Allow restricted settings, and turn on Parapar control again. The three dots appear only after Android has shown the message once. To just see the phone on your PC, you do not need any of this.',
  },
  {
    question: 'My phone refuses to install the app. Why?',
    answer:
      'Google Play Protect blocks apps from a browser that contain the accessibility permission, in many countries. The normal Android download does not contain it. Only the app with control does, because clicking and typing on the phone is impossible without it.',
  },
  {
    question: 'How do I get updates?',
    answer:
      'Parapar installs new versions by itself, on the PC while nobody uses it. On the phone, tap Update automatically in the app once; before Android 12, the phone asks each time. Every version is signed, and Parapar refuses any other. Your devices stay connected. Coming from version 0.8 or older? Click Update now on the PC, and download the phone app here once more.',
  },
  {
    question: 'Does it work with a Mac, Linux or an iPhone?',
    answer:
      'Not yet. Parapar lists them when they are on your network, but it runs only on Windows and Android for now.',
  },
  {
    question: 'Does anything leave my network?',
    answer:
      'Your mouse, keyboard, clipboard and screens go directly from device to device, encrypted with the Noise protocol. There is no account and no server in between. Every few hours Parapar asks GitHub whether there is a new version, without sending anything about you. You can turn that off.',
  },
  {
    question: 'What does not work?',
    answer:
      'The login screen, administrator prompts and Ctrl+Alt+Del cannot be controlled. Games that capture the mouse may not follow it to another PC. There is no sound, and protected apps such as banking stay black when the phone is shown.',
  },
  {
    question: 'How well is it tested?',
    answer:
      'Parapar is young. Sharing, Duplicate and the phone functions were tested between simulated Windows desktops and an Android 14 emulator. Extend has not run on real Windows yet. If something does not work on your devices, please open an issue on GitHub.',
  },
] as const

export const Questions: FC = () => {
  return (
    <section id="questions">
      <SectionHeading title="Good to know" />
      <div className="grid gap-3">
        {QUESTIONS.map(({ question, answer }) => (
          <Disclosure key={question} title={question}>
            <p>{answer}</p>
          </Disclosure>
        ))}
      </div>
    </section>
  )
}
