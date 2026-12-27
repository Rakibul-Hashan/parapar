import type { Metadata, Viewport } from 'next'
import localFont from 'next/font/local'
import type { FC, ReactNode } from 'react'
import './globals.css'

const urbanist = localFont({
  src: [
    { path: '../fonts/Urbanist-Regular.ttf', weight: '400' },
    { path: '../fonts/Urbanist-Medium.ttf', weight: '500' },
    { path: '../fonts/Urbanist-SemiBold.ttf', weight: '600' },
  ],
  variable: '--font-urbanist',
  display: 'swap',
})

// Vercel gives its address without the protocol.
const vercelHost = process.env.VERCEL_PROJECT_PRODUCTION_URL
const siteUrl = process.env.NEXT_PUBLIC_SITE_URL ?? (vercelHost ? `https://${vercelHost}` : 'http://localhost:3000')

const title = 'Parapar: one mouse and keyboard for all your PCs'
const description =
  'Move your pointer from one Windows PC to the next, copy on one and paste on the other, and use your Android phone from your desk. Free download.'

export const metadata: Metadata = {
  // Link previews need a full address. Next.js adds the base path, so only the host belongs here.
  metadataBase: new URL(new URL(siteUrl).origin),
  title,
  description,
  openGraph: { title, description, type: 'website' },
}

export const viewport: Viewport = { themeColor: '#e0e1e5' }

type RootLayoutProps = { children: ReactNode }

const RootLayout: FC<RootLayoutProps> = ({ children }) => {
  return (
    <html lang="en" className={urbanist.variable}>
      <body className="font-sans">{children}</body>
    </html>
  )
}

export default RootLayout
