import { ImageResponse } from "next/og";

// Solid tile fallback for browsers that skip the adaptive SVG. The light mark stays
// readable on both light and dark tabs.
export const size = { width: 32, height: 32 };
export const contentType = "image/png";

export default function Icon() {
  return new ImageResponse(
    (
      <div
        style={{
          width: "100%",
          height: "100%",
          background: "#1c1c1c",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        <svg width="22" height="22" viewBox="0 0 30 30">
          <path
            d="M0.000 0.000 L9.000 0.000 L9.000 21.000 L18.000 21.000 L18.000 15.000 L30.000 15.000 L30.000 30.000 L6.000 30.000 A6.000 6.000 0 0 1 0.000 24.000 Z"
            fill="#f6f6f4"
          />
          <rect x="18.000" y="3.000" width="12.000" height="9.000" rx="0.900" fill="#1f8a5b" />
        </svg>
      </div>
    ),
    size,
  );
}
