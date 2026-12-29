import type { MetadataRoute } from 'next'
import { SITE_URL } from '@/config/site'

// A static export writes this file once, at build time.
export const dynamic = 'force-static'

const robots = (): MetadataRoute.Robots => ({
  rules: { userAgent: '*', allow: '/' },
  sitemap: `${SITE_URL}/sitemap.xml`,
})

export default robots
