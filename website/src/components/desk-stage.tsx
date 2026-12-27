'use client'

import { useState, type FC } from 'react'
import { cn } from '@/lib/cn'
import { useDeskStage, type Computer, type Side } from '@/hooks/use-desk-stage'
import { Grainy, type Hue } from './grainy'
import { ArrowPointer, MonitorIcon, PointerIcon, TouchingIcon } from './icons'
import { LineArt, type Art } from './line-art'

/** Where the middle of each screen rests, in halves of a screen from the middle of the desk. */
const REST: Record<Side, Record<Computer, string>> = {
  right: { desk: '[--x:-1] [--y:0]', laptop: '[--x:1] [--y:0]' },
  left: { desk: '[--x:1] [--y:0]', laptop: '[--x:-1] [--y:0]' },
  top: { desk: '[--x:0] [--y:1]', laptop: '[--x:0] [--y:-1]' },
  bottom: { desk: '[--x:0] [--y:-1]', laptop: '[--x:0] [--y:1]' },
}

const PLACE =
  'absolute top-[calc(50%-2.25rem)] left-1/2 h-(--h) w-(--w) translate-x-[calc(-50%+var(--x)*(50%+3px)+var(--dx,0px))] translate-y-[calc(-50%+var(--y)*(50%+3px)+var(--dy,0px))]'

const SCREENS: Record<Computer, { name: string; hue: Hue; art: Art }> = {
  desk: { name: 'Desk PC', hue: 'amber', art: 'rings' },
  laptop: { name: 'Laptop', hue: 'violet', art: 'chain' },
}

const WHERE: Record<Side, string> = {
  left: 'to the left of',
  right: 'to the right of',
  top: 'above',
  bottom: 'below',
}

type ScreenCardProps = { computer: Computer; isActive: boolean }

const ScreenCard: FC<ScreenCardProps> = ({ computer, isActive }) => {
  const { name, hue, art } = SCREENS[computer]
  return (
    <Grainy hue={hue} className="squircle-card flex size-full flex-col justify-between p-4 sm:p-6">
      <div className="flex items-start justify-between">
        <MonitorIcon className="size-6 sm:size-7" />
        <span
          className={cn(
            'grid size-9 place-items-center rounded-full bg-surface text-ink transition-[scale,opacity] duration-300 sm:size-11',
            !isActive && 'scale-50 opacity-0',
          )}
        >
          <PointerIcon className="size-5" />
        </span>
      </div>
      <LineArt art={art} className="absolute inset-x-0 top-[14%] mx-auto w-3/5" />
      <div>
        <p className="text-xl font-medium sm:text-3xl">{name}</p>
        <p className="text-sm sm:text-lg">{isActive ? 'Has your mouse and keyboard' : 'Waiting'}</p>
      </div>
    </Grainy>
  )
}

/** The app's Computers page as something to try: drag a screen, cross with the pointer. */
export const DeskStage: FC = () => {
  const [isTouched, setIsTouched] = useState(false)
  const { side, active, isDragging, isShownByItself, laptopProps, stageProps, enter } = useDeskStage()
  const isStacked = side === 'top' || side === 'bottom'

  return (
    <div
      {...stageProps}
      className={cn(
        'squircle-panel relative h-94 overflow-hidden bg-panel ring-1 ring-white/60 [--h:8.6rem] [--w:44%] ring-inset sm:h-128',
        // Two screens above each other have to share the height.
        isStacked ? 'sm:[--h:13.2rem] sm:[--w:21rem]' : 'lg:[--h:17rem] lg:[--w:27rem] sm:[--h:13.2rem] sm:[--w:21rem]',
      )}
    >
      <div
        className={cn(PLACE, REST[side].desk, 'transition-[translate,width,height] duration-500 ease-settle')}
        onPointerEnter={() => enter('desk')}
      >
        <div className="size-full animate-arrive-left">
          <ScreenCard computer="desk" isActive={active === 'desk'} />
        </div>
      </div>

      <button
        type="button"
        aria-label="Laptop. Drag it, or use the arrow keys, to put it on another side of the desk PC."
        {...laptopProps}
        onPointerEnter={() => enter('laptop')}
        onPointerDown={(event) => {
          setIsTouched(true)
          laptopProps.onPointerDown(event)
        }}
        className={cn(
          PLACE,
          REST[side].laptop,
          'squircle-card cursor-grab touch-none text-left outline-offset-4 select-none',
          isDragging ? 'z-10 cursor-grabbing' : 'transition-[translate,width,height] duration-500 ease-settle',
        )}
      >
        <div className="size-full animate-arrive-right">
          <ScreenCard computer="laptop" isActive={active === 'laptop'} />
        </div>
      </button>

      <span
        aria-hidden="true"
        className={cn(
          'absolute top-[calc(50%-2.25rem)] left-1/2 z-10 -mt-4.5 -ml-7 grid h-9 w-14 place-items-center rounded-full bg-surface animate-join transition-opacity',
          isStacked && 'rotate-90',
          isDragging && 'opacity-0',
        )}
      >
        <TouchingIcon className="size-7" />
      </span>

      {isShownByItself && (
        <div
          aria-hidden="true"
          className={cn(PLACE, REST[side][active], 'pointer-events-none z-20 transition-[translate] duration-1000 ease-in-out')}
        >
          <ArrowPointer className="absolute top-[58%] left-[56%] w-6 drop-shadow-md sm:w-7" />
        </div>
      )}

      <p
        aria-live="polite"
        className="absolute inset-x-4 bottom-4 flex min-h-12 items-center gap-3 rounded-full bg-surface px-5 sm:text-lg"
      >
        <span className="size-2.5 shrink-0 rounded-full bg-good" />
        {isTouched ? `Laptop is ${WHERE[side]} the desk PC. Cross there.` : 'Try it: drag the laptop to where yours stands.'}
      </p>
    </div>
  )
}
