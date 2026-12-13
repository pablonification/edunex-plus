// Kilas's own colours around its page, the same in light and dark: the page is always its own dark card
// (src/recap/page.css `--night`, and the black around it), so what the app draws around it (the strips under the
// phone's bars, the shape that waits for the page) takes these, not the theme's. As the first minute's stage keeps its
// own (shell/first-minute/colors.ts).
export const RECAP_COLORS = {
  /** The card's dark (`--night`). */
  night: "#121212",
  /** Around the card where the screen is wider or squatter than it (`.recap`'s own background). */
  around: "#050506",
  /** The story's progress bars before they fill: white at a quarter. */
  bar: "rgba(255,255,255,0.25)",
} as const;
