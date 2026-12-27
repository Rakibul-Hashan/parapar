import type { FC, SVGProps } from 'react'

const Icon: FC<SVGProps<SVGSVGElement>> = ({ children, ...props }) => {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...props}
    >
      {children}
    </svg>
  )
}

export const WindowsIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}>
      <path d="M3 5.6 10.6 4.5v7H3zM11.6 4.4 21 3v8.5h-9.4zM3 12.5h7.6v7L3 18.4zM11.6 12.5H21V21l-9.4-1.4z" />
    </svg>
  )
}

export const PhoneIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <Icon {...props}>
      <rect x="7" y="3" width="10" height="18" rx="2.5" />
      <path d="M11 18h2" />
    </Icon>
  )
}

export const MonitorIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <Icon {...props}>
      <rect x="3" y="4" width="18" height="12.5" rx="2.2" />
      <path d="M3 13h18M12 16.5V20M8.5 20h7" />
    </Icon>
  )
}

export const PointerIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <Icon {...props}>
      <path d="m5 4 5 15.5 2.7-6.3 6.3-2.7z" />
    </Icon>
  )
}

export const PlayIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}>
      <path d="M8.5 5.6v12.8a.8.8 0 0 0 1.2.7l10.2-6.4a.8.8 0 0 0 0-1.4L9.7 4.9a.8.8 0 0 0-1.2.7z" />
    </svg>
  )
}

export const PauseIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <Icon {...props}>
      <path d="M9 6v12M15 6v12" strokeWidth={2.4} />
    </Icon>
  )
}

export const PlusIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <Icon {...props}>
      <path d="M12 5v14M5 12h14" />
    </Icon>
  )
}

export const TouchingIcon: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <Icon {...props}>
      <path d="m9 8-4 4 4 4M15 8l4 4-4 4" />
    </Icon>
  )
}

/** The Windows pointer, as it looks in the recordings. */
export const ArrowPointer: FC<SVGProps<SVGSVGElement>> = (props) => {
  return (
    <svg viewBox="0 0 17 24" aria-hidden="true" {...props}>
      <path
        d="M2 2v17l4-3.8 2.6 6 2.8-1.2-2.5-5.8h5.4z"
        fill="var(--color-ink)"
        stroke="#fff"
        strokeWidth={1.5}
        strokeLinejoin="round"
      />
    </svg>
  )
}
