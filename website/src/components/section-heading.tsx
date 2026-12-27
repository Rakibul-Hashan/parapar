import type { FC, ReactNode } from 'react'

type SectionHeadingProps = { title: string; children?: ReactNode }

export const SectionHeading: FC<SectionHeadingProps> = ({ title, children }) => {
  return (
    <div className="mb-10 max-w-3xl">
      <h2 className="text-4xl sm:text-6xl">{title}</h2>
      {children && <p className="mt-4 text-lg text-muted sm:text-xl">{children}</p>}
    </div>
  )
}
