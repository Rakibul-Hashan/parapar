/** Files in public/ do not get the base path by themselves in a static export. */
export const asset = (path: `/${string}`) => `${process.env.NEXT_PUBLIC_BASE_PATH ?? ''}${path}`
