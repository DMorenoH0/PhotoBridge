// Minimal SVG icon set (Fluent-inspired outline style, currentColor).

import type { SVGProps } from "react";

type IconProps = SVGProps<SVGSVGElement>;

function Base({ children, ...props }: IconProps & { children: React.ReactNode }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
      width="20"
      height="20"
      aria-hidden="true"
      {...props}
    >
      {children}
    </svg>
  );
}

export const IconHome = (p: IconProps) => (
  <Base {...p}>
    <path d="M3 10.5 12 3l9 7.5" />
    <path d="M5 9.5V21h14V9.5" />
    <path d="M9.5 21v-6h5v6" />
  </Base>
);

export const IconPhone = (p: IconProps) => (
  <Base {...p}>
    <rect x="6" y="2.5" width="12" height="19" rx="2.4" />
    <path d="M10.5 5.5h3" />
    <circle cx="12" cy="18.4" r="0.9" fill="currentColor" stroke="none" />
  </Base>
);

export const IconImages = (p: IconProps) => (
  <Base {...p}>
    <rect x="3" y="4" width="18" height="16" rx="2.2" />
    <circle cx="8.5" cy="9.5" r="1.7" />
    <path d="m4 17 5-4.5 4 3.5 3-2.5 4 3.5" />
  </Base>
);

export const IconTransfer = (p: IconProps) => (
  <Base {...p}>
    <path d="M4 8h13" />
    <path d="m13.5 4.5 3.5 3.5-3.5 3.5" />
    <path d="M20 16H7" />
    <path d="M10.5 12.5 7 16l3.5 3.5" />
  </Base>
);

export const IconHistory = (p: IconProps) => (
  <Base {...p}>
    <path d="M3.5 12a8.5 8.5 0 1 0 2.6-6.1" />
    <path d="M3 4v4h4" />
    <path d="M12 7.5V12l3 2" />
  </Base>
);

export const IconSettings = (p: IconProps) => (
  <Base {...p}>
    <circle cx="12" cy="12" r="3.1" />
    <path d="M12 2.8v2.6M12 18.6v2.6M4.9 4.9l1.8 1.8M17.3 17.3l1.8 1.8M2.8 12h2.6M18.6 12h2.6M4.9 19.1l1.8-1.8M17.3 6.7l1.8-1.8" />
  </Base>
);

export const IconRefresh = (p: IconProps) => (
  <Base {...p}>
    <path d="M20 11a8 8 0 1 0-2.3 6.3" />
    <path d="M20 4.5V11h-6.5" />
  </Base>
);

export const IconFolder = (p: IconProps) => (
  <Base {...p}>
    <path d="M3 7.5A2.5 2.5 0 0 1 5.5 5h4l2 2.5h7A2.5 2.5 0 0 1 21 10v7a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17Z" />
  </Base>
);

export const IconSearch = (p: IconProps) => (
  <Base {...p}>
    <circle cx="10.8" cy="10.8" r="6.3" />
    <path d="m16 16 4.5 4.5" />
  </Base>
);

export const IconPlay = (p: IconProps) => (
  <Base {...p}>
    <path d="M8 5.5v13l10.5-6.5Z" />
  </Base>
);

export const IconCheck = (p: IconProps) => (
  <Base {...p}>
    <path d="m4.5 12.5 5 5 10-11" />
  </Base>
);

export const IconAlert = (p: IconProps) => (
  <Base {...p}>
    <path d="M12 3.5 21.5 20h-19Z" />
    <path d="M12 9.5v4.5" />
    <circle cx="12" cy="17" r="0.8" fill="currentColor" stroke="none" />
  </Base>
);

export const IconClose = (p: IconProps) => (
  <Base {...p}>
    <path d="m5.5 5.5 13 13M18.5 5.5l-13 13" />
  </Base>
);

export const IconPause = (p: IconProps) => (
  <Base {...p}>
    <path d="M9 5v14M15 5v14" />
  </Base>
);

export const IconStop = (p: IconProps) => (
  <Base {...p}>
    <rect x="6.5" y="6.5" width="11" height="11" rx="1.6" />
  </Base>
);

export const IconMap = (p: IconProps) => (
  <Base {...p}>
    <path d="m3 6.5 6-2 6 2 6-2v13l-6 2-6-2-6 2Z" />
    <path d="M9 4.5v13M15 6.5v13" />
  </Base>
);

export const IconChevron = (p: IconProps) => (
  <Base {...p}>
    <path d="m8.5 5 7 7-7 7" />
  </Base>
);

export const IconSpinner = (p: IconProps) => (
  <svg
    viewBox="0 0 24 24"
    width="20"
    height="20"
    aria-hidden="true"
    className={`spin ${p.className ?? ""}`}
    {...p}
  >
    <circle
      cx="12"
      cy="12"
      r="8.5"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinecap="round"
      strokeDasharray="38 16"
    />
  </svg>
);

export const IconShield = (p: IconProps) => (
  <Base {...p}>
    <path d="M12 2.8 20 6v5.2c0 5-3.4 8.4-8 10-4.6-1.6-8-5-8-10V6Z" />
    <path d="m8.5 11.7 2.5 2.5 4.5-5" />
  </Base>
);
