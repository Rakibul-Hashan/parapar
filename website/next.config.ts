import type { NextConfig } from 'next'

// Only for a host that serves the site below a path. On Vercel it is at the root.
const basePath = process.env.NEXT_PUBLIC_BASE_PATH ?? ''

const nextConfig: NextConfig = {
  output: 'export',
  basePath,
  trailingSlash: true,
  images: { unoptimized: true },
  // This folder is a project of its own inside the Parapar repository.
  turbopack: { root: import.meta.dirname },
}

export default nextConfig
