// Use the spelling returned by Git/DevDock after native path resolution.
// Do not case-fold directory components or Unix filenames containing backslashes.
export function projectPathKey(path: string): string {
  const windows = /^(?:[a-z]:[\\/]|\\\\|\/\/)/i.test(path)
  const value = windows ? path.replace(/\\/g, '/').replace(/^[a-z]:/i, drive => drive.toUpperCase()) : path
  return /^[A-Z]:\/$/.test(value) ? value : value.replace(/\/+$/, '') || (value ? '/' : '')
}
