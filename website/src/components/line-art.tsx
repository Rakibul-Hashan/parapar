import type { FC, SVGProps } from 'react'

export type Art = 'rings' | 'chain' | 'fans' | 'sunrise'

const FAINT = 0.32
const THIN = 0.55

const Rings: FC = () => {
  return (
    <>
      {[1, 2, 3, 4, 5].map((ring) => (
        <ellipse key={ring} rx={ring * 20} ry={ring * 6.8} opacity={ring % 2 ? THIN : FAINT} />
      ))}
      <g fill="#fff" stroke="none">
        <circle r="2.6" />
        <circle cx="-100" r="1.9" />
        <circle cx="80" r="1.9" />
        <circle cy="34" r="1.9" />
      </g>
    </>
  )
}

const Chain: FC = () => {
  return (
    <>
      <path d="M-100 0H100" opacity={FAINT} />
      {[-52, -26, 0, 26, 52].map((x) => (
        <circle key={x} cx={x} r="42" opacity={x === 0 ? THIN : FAINT} />
      ))}
      <g fill="#fff" stroke="none">
        <circle cx="-100" r="2.3" />
        <circle r="2.3" />
        <circle cx="100" r="2.3" />
      </g>
    </>
  )
}

const Fans: FC = () => {
  return (
    <>
      {[-42, -31.5, -21, -10.5, 0, 10.5, 21, 31.5, 42].map((y) => (
        <path key={y} d={`M-80 ${y}L80 ${-y}`} opacity={y % 42 ? FAINT : THIN} />
      ))}
      <ellipse cx="-80" rx="9" ry="42" opacity={THIN} />
      <ellipse cx="80" rx="9" ry="42" opacity={THIN} />
      <circle r="2.6" fill="#fff" stroke="none" />
    </>
  )
}

const Sunrise: FC = () => {
  return (
    <g transform="translate(0 22)">
      <path d="M-100 0H100" opacity={FAINT} />
      <path d="M-92 0a30 30 0 0 1 60 0M32 0a30 30 0 0 1 60 0" opacity={FAINT} />
      <path d="M-50 0a50 50 0 0 1 100 0" opacity={THIN} />
      <g fill="#fff" stroke="none">
        <circle cx="-62" cy="-30" r="2" />
        <circle cy="-50" r="2" />
        <circle cx="62" cy="-30" r="2" />
      </g>
    </g>
  )
}

const DRAWINGS: Record<Art, FC> = { rings: Rings, chain: Chain, fans: Fans, sunrise: Sunrise }

type LineArtProps = SVGProps<SVGSVGElement> & { art: Art }

/** The app's own line drawings (src/ui/shapes.rs). */
export const LineArt: FC<LineArtProps> = ({ art, ...props }) => {
  const Drawing = DRAWINGS[art]
  return (
    <svg viewBox="-104 -48 208 96" fill="none" stroke="#fff" strokeWidth={0.9} aria-hidden="true" {...props}>
      <Drawing />
    </svg>
  )
}
