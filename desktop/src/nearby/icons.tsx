import type { ReactNode } from 'react';

const icon = (shape: ReactNode) =>
  function Icon({ size = 18 }: { size?: number }) {
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {shape}
      </svg>
    );
  };

export const NearbyIcon = icon(<path d="M4.500 15.500a9 9 0 1 1 15 0M8 13.500a5 5 0 1 1 8 0M12 10v.01M8.500 20l3.500-4.500 3.500 4.500z" />);
export const ComputerIcon = icon(<path d="M5 5h14v10H5zM3 19h18" />);
export const TrustedIcon = icon(<path d="M12 3l7 3v5.500c0 4.500-3 7.500-7 9.500-4-2-7-5-7-9.500V6zM9 11.500l2.200 2.200L15.200 9.700" />);
