import type { Metadata, Viewport } from 'next'
import localFont from 'next/font/local'
import type { FC, ReactNode } from 'react'
import { SITE_URL } from '@/config/site'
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

const title = 'Parapar: one mouse and keyboard for all your PCs'
const description =
  'Move your pointer from one Windows PC to the next, copy on one and paste on the other, and use your Android phone from your desk. Free download.'

export const metadata: Metadata = {
  // Link previews need a full address. Next.js adds the base path, so only the host belongs here.
  metadataBase: new URL(new URL(SITE_URL).origin),
  title,
  description,
  // One official address, so search engines do not count the vercel.app one as a second site.
  alternates: { canonical: `${SITE_URL}/` },
  openGraph: { title, description, type: 'website', url: `${SITE_URL}/`, siteName: 'Parapar' },
  twitter: { card: 'summary_large_image' },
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
