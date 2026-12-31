/** App mark: indigo tile, white mouse, mint charge. Gradients live in `MarkDefs`, rendered once. */
export function MarkDefs() {
  return (
    <svg width="0" height="0" style={{ position: "absolute" }} aria-hidden="true">
      <defs>
        <linearGradient id="sm-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stop-color="#5A64DD" />
          <stop offset=".55" stop-color="#2E3378" />
          <stop offset="1" stop-color="#16183A" />
        </linearGradient>
        <linearGradient id="sm-fill" x1="0" y1="1" x2="0" y2="0">
          <stop offset="0" stop-color="#22B77C" />
          <stop offset="1" stop-color="#8EF0C4" />
        </linearGradient>
        <linearGradient id="sm-sheen" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="#fff" stop-opacity=".22" />
          <stop offset=".5" stop-color="#fff" stop-opacity="0" />
        </linearGradient>
        <clipPath id="sm-body">
          <path d={BODY} />
        </clipPath>
      </defs>
    </svg>
  );
}

const BODY = "M24 9C17.6 9 14.5 13.4 14.5 19.2v10.3c0 5.6 4 9.5 9.5 9.5s9.5-3.9 9.5-9.5V19.2C33.5 13.4 30.4 9 24 9Z";

export function Mark(props: { size: number }) {
  return (
    <svg width={props.size} height={props.size} viewBox="0 0 48 48" aria-hidden="true">
      <rect width="48" height="48" rx="12" fill="url(#sm-bg)" />
      <rect width="48" height="48" rx="12" fill="url(#sm-sheen)" />
      <rect x=".75" y=".75" width="46.5" height="46.5" rx="11.25" fill="none" stroke="rgba(255,255,255,.18)" stroke-width="1.5" />
      <g clip-path="url(#sm-body)">
        <rect x="14" y="8" width="20" height="32" fill="rgba(255,255,255,.1)" />
        <path d="M13 25.6q2.75-1.7 5.5 0t5.5 0 5.5 0 5.5 0V41H13Z" fill="url(#sm-fill)" />
      </g>
      <path d={BODY} fill="none" stroke="#fff" stroke-width="2.6" stroke-linejoin="round" />
      <path d="M24 9v8.2" stroke="#fff" stroke-width="2.6" stroke-linecap="round" />
    </svg>
  );
}

const line = { fill: "none", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round", "stroke-linejoin": "round" } as const;

export function RefreshIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M13.5 8a5.5 5.5 0 1 1-1.6-3.9M13.5 2.5v3h-3" {...line} />
    </svg>
  );
}

export function Bolt(props: { size?: number }) {
  return (
    <svg width={props.size ?? 16} height={props.size ?? 16} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M9 1.5L3.5 9H7.5L6.5 14.5 12.5 6.5H8.5Z" fill="currentColor" />
    </svg>
  );
}
