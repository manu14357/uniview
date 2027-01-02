/** Tabs that lie behind each other. */
export function GroupIcon({ size = 18 }: { size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4 20V10h5l2 2.500h9V20zM7 7h4.500l2 2.500H20M10 4h4.500l2 2.500H20" />
    </svg>
  );
}
