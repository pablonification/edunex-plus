// Kilas's drawings: the app's mark, the six characters of the type cards with the sky behind them, and the
// covers, each course's "album art" drawn from its code and its hue. All of it is SVG written here; the one
// picture file is the partner's logo.
import type { RecapType } from "../core/recap";
import ganesaSpace from "./ganesa-space.png";
import { hash, rng } from "./seeded";
import type { CourseLook } from "./view";

/** Shapes the page draws from by id, put in once at the top of the page. Every id starts with "recap-". */
export const DEFS = `
<svg width="0" height="0" style="position:absolute" aria-hidden="true">
  <defs>
    <filter id="recap-ol" x="-4%" y="-14%" width="108%" height="128%"><feMorphology in="SourceAlpha" operator="erode" radius="1.8" result="e"/><feComposite in="SourceGraphic" in2="e" operator="out"/></filter>
    <!-- The mark from assets/icon.svg, as drawn by scripts/make-icons.mjs -->
    <symbol id="recap-eplus" viewBox="100 100 824 824">
      <clipPath id="recap-eo"><circle cx="460" cy="566" r="218"/></clipPath>
      <path d="M630,566 A170,170 0 1 0 573.8,692.3" fill="none" stroke="#fff" stroke-width="96"/>
      <circle cx="573.8" cy="692.3" r="48" fill="#fff"/>
      <rect x="242" y="525" width="436" height="82" clip-path="url(#recap-eo)" fill="#fff"/>
      <path d="M640,338 H776 M708,270 V406" fill="none" stroke="#fff" stroke-width="64" stroke-linecap="round"/>
    </symbol>
    <!-- Its two parts on their own, for the shapes behind each chapter -->
    <symbol id="recap-plus" viewBox="0 0 100 100"><path d="M50 17V83M17 50H83" fill="none" stroke="currentColor" stroke-width="30" stroke-linecap="round"/></symbol>
    <symbol id="recap-ering" viewBox="194 300 532 532">
      <path d="M630,566 A170,170 0 1 0 573.8,692.3" fill="none" stroke="currentColor" stroke-width="96"/>
      <circle cx="573.8" cy="692.3" r="48" fill="currentColor"/>
      <rect x="242" y="525" width="436" height="82" clip-path="url(#recap-eo)" fill="currentColor"/>
    </symbol>
    <linearGradient id="recap-night" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".14"/><stop offset="1" stop-color="#000" stop-opacity=".55"/></linearGradient>
    <clipPath id="recap-beeclip"><ellipse cx="150" cy="128" rx="58" ry="60"/></clipPath>
    <!-- The sky behind every type card. Its colour, its moon or sun, its stars and its clouds come from the type. -->
    <g id="recap-artbg">
      <rect width="300" height="210" style="fill:var(--sky,#2c2296)"/><rect width="300" height="210" fill="url(#recap-night)"/>
      <circle cx="236" cy="50" r="46" fill="#fff" opacity=".07"/><circle cx="236" cy="50" r="27" style="fill:var(--orb,#fff3d0)"/>
      <g style="opacity:var(--stars,1)"><circle cx="226" cy="42" r="5" fill="#ecdcae"/><circle cx="244" cy="58" r="3.5" fill="#ecdcae"/>
        <g fill="#fff"><circle cx="34" cy="30" r="1.8"/><circle cx="72" cy="62" r="1.2"/><circle cx="52" cy="112" r="1.5"/><circle cx="270" cy="118" r="1.4"/><circle cx="186" cy="22" r="1.3"/><circle cx="118" cy="26" r="1"/><circle cx="20" cy="150" r="1.2"/><circle cx="282" cy="160" r="1"/></g></g>
      <g fill="#fff" style="opacity:var(--clouds,0)"><path d="M22 58a12 12 0 0 1 22-6a15 15 0 0 1 28 6a10 10 0 0 1 0 20H26a10 10 0 0 1-4-20Z" opacity=".5"/><path d="M196 112a9 9 0 0 1 17-4a11 11 0 0 1 21 4a8 8 0 0 1 0 15h-35a8 8 0 0 1-3-15Z" opacity=".32"/></g>
      <path d="M0 150Q60 132 110 150T220 146T300 152V210H0Z" fill="#000" opacity=".38"/>
    </g>
    <!-- 1 · the owl: the night type -->
    <g id="recap-ch-owl">
      <rect x="40" y="181" width="220" height="9" rx="4.5" fill="#5a45d6"/>
      <path d="M100 74L112 44L134 66Z M200 74L188 44L166 66Z" fill="#8b6dff"/>
      <ellipse cx="150" cy="122" rx="60" ry="66" fill="#8b6dff"/>
      <path d="M92 118Q84 156 106 180Q112 150 104 112Z M208 118Q216 156 194 180Q188 150 196 112Z" fill="#5a45d6"/>
      <ellipse cx="150" cy="146" rx="34" ry="38" fill="#c9bbff"/>
      <path d="M138 140l6 6l6-6 M150 140l6 6l6-6 M144 156l6 6l6-6" fill="none" stroke="#8b6dff" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
      <g class="owl-eye"><circle cx="126" cy="104" r="25" fill="#fff3d0"/><circle cx="174" cy="104" r="25" fill="#fff3d0"/>
        <circle cx="129" cy="105" r="12" fill="#0d0b33"/><circle cx="171" cy="105" r="12" fill="#0d0b33"/>
        <circle cx="133" cy="100" r="4" fill="#fff"/><circle cx="175" cy="100" r="4" fill="#fff"/></g>
      <path d="M150 112L159 124L150 136L141 124Z" fill="#ffb23e"/>
      <rect x="130" y="176" width="14" height="9" rx="4.5" fill="#ffb23e"/><rect x="156" y="176" width="14" height="9" rx="4.5" fill="#ffb23e"/>
    </g>
    <!-- 2 · the hare: The Deadline Racer, ears back, headband flying -->
    <g id="recap-ch-hare">
      <path d="M22 100H64M8 126H56M28 152H70" stroke="#fff" stroke-width="5" stroke-linecap="round" opacity=".5"/>
      <rect x="40" y="181" width="220" height="9" rx="4.5" fill="#7d1238"/>
      <g transform="rotate(-14 150 96)">
        <ellipse cx="127" cy="46" rx="15" ry="44" fill="#fff4ea"/><ellipse cx="127" cy="50" rx="7" ry="31" fill="#ffaec2"/>
        <ellipse cx="171" cy="46" rx="15" ry="44" fill="#fff4ea"/><ellipse cx="171" cy="50" rx="7" ry="31" fill="#ffaec2"/>
      </g>
      <ellipse cx="150" cy="128" rx="58" ry="60" fill="#fff4ea"/>
      <ellipse cx="150" cy="160" rx="30" ry="24" fill="#fff"/>
      <path d="M95 96Q150 74 205 96" fill="none" stroke="#ffd24a" stroke-width="10" stroke-linecap="round"/>
      <path d="M203 95L232 82M203 95L236 104" stroke="#ffd24a" stroke-width="7" stroke-linecap="round"/>
      <g class="owl-eye"><circle cx="128" cy="116" r="15" fill="#2b1020"/><circle cx="172" cy="116" r="15" fill="#2b1020"/>
        <circle cx="133" cy="110" r="5" fill="#fff"/><circle cx="177" cy="110" r="5" fill="#fff"/></g>
      <circle cx="108" cy="136" r="9" fill="#ffaec2" opacity=".75"/><circle cx="192" cy="136" r="9" fill="#ffaec2" opacity=".75"/>
      <path d="M143 132h14l-7 8Z" fill="#ff6f96"/>
      <path d="M150 140v5M150 145q-7 7-13 2M150 145q7 7 13 2" stroke="#2b1020" stroke-width="2.5" fill="none" stroke-linecap="round"/>
      <ellipse cx="128" cy="184" rx="17" ry="7" fill="#fff4ea"/><ellipse cx="172" cy="184" rx="17" ry="7" fill="#fff4ea"/>
    </g>
    <!-- 3 · the rooster: The Early Finisher, up before the sun -->
    <g id="recap-ch-rooster">
      <rect x="40" y="181" width="220" height="9" rx="4.5" fill="#8a3418"/>
      <path d="M106 150Q50 142 54 84Q80 114 112 120Z" fill="#1f5d6b"/><path d="M106 160Q42 172 32 120Q66 142 110 138Z" fill="#2c8a8f"/><path d="M110 170Q62 198 38 162Q74 168 112 152Z" fill="#134352"/>
      <circle cx="132" cy="62" r="12" fill="#d7263d"/><circle cx="151" cy="53" r="15" fill="#d7263d"/><circle cx="170" cy="62" r="12" fill="#d7263d"/>
      <ellipse cx="150" cy="126" rx="56" ry="62" fill="#fff6e6"/>
      <path d="M98 124Q88 156 108 178Q116 152 108 118Z M202 124Q212 156 192 178Q184 152 192 118Z" fill="#f0d9b0"/>
      <g class="owl-eye"><circle cx="128" cy="104" r="14" fill="#2b1020"/><circle cx="172" cy="104" r="14" fill="#2b1020"/>
        <circle cx="133" cy="99" r="4.5" fill="#fff"/><circle cx="177" cy="99" r="4.5" fill="#fff"/></g>
      <ellipse cx="150" cy="140" rx="8" ry="12" fill="#d7263d"/>
      <path d="M150 112L163 124L150 136L137 124Z" fill="#ffb23e"/>
      <rect x="130" y="176" width="14" height="9" rx="4.5" fill="#ffb23e"/><rect x="156" y="176" width="14" height="9" rx="4.5" fill="#ffb23e"/>
    </g>
    <!-- 4 · the cat: The Regular, always in its seat -->
    <g id="recap-ch-cat">
      <path d="M194 170Q246 172 238 122" stroke="#1d1a2b" stroke-width="15" fill="none" stroke-linecap="round"/>
      <rect x="40" y="181" width="220" height="9" rx="4.5" fill="#6b4a06"/>
      <path d="M98 92L104 40L142 68Z M202 92L196 40L158 68Z" fill="#1d1a2b"/>
      <path d="M109 76L111 54L128 68Z M191 76L189 54L172 68Z" fill="#ff8fab"/>
      <ellipse cx="150" cy="126" rx="60" ry="62" fill="#1d1a2b"/>
      <ellipse cx="150" cy="162" rx="24" ry="20" fill="#34304a"/>
      <g class="owl-eye"><circle cx="126" cy="108" r="19" fill="#ffe066"/><circle cx="174" cy="108" r="19" fill="#ffe066"/>
        <ellipse cx="126" cy="108" rx="6.5" ry="14" fill="#1d1a2b"/><ellipse cx="174" cy="108" rx="6.5" ry="14" fill="#1d1a2b"/>
        <circle cx="130" cy="101" r="3.5" fill="#fff"/><circle cx="178" cy="101" r="3.5" fill="#fff"/></g>
      <path d="M144 128h12l-6 7Z" fill="#ff8fab"/>
      <path d="M150 135q-7 9-14 3M150 135q7 9 14 3" stroke="#8d88ad" stroke-width="2.5" fill="none" stroke-linecap="round"/>
      <path d="M110 132L80 126M110 139L80 143M190 132L220 126M190 139L220 143" stroke="#fff" stroke-width="2" opacity=".55" stroke-linecap="round"/>
      <ellipse cx="130" cy="183" rx="16" ry="7" fill="#34304a"/><ellipse cx="170" cy="183" rx="16" ry="7" fill="#34304a"/>
    </g>
    <!-- 5 · the bee: The Finisher, everything done, nothing dropped -->
    <g id="recap-ch-bee">
      <path d="M14 176Q46 128 76 164T128 168" stroke="#fff" stroke-width="3.5" stroke-dasharray="1 10" stroke-linecap="round" fill="none" opacity=".7"/>
      <ellipse cx="108" cy="74" rx="30" ry="42" fill="#fff" opacity=".8" transform="rotate(-30 108 74)"/><ellipse cx="192" cy="74" rx="30" ry="42" fill="#fff" opacity=".8" transform="rotate(30 192 74)"/>
      <path d="M136 76Q128 50 114 46M164 76Q172 50 186 46" stroke="#2b2140" stroke-width="4" fill="none" stroke-linecap="round"/><circle cx="114" cy="46" r="6.5" fill="#2b2140"/><circle cx="186" cy="46" r="6.5" fill="#2b2140"/>
      <path d="M150 198l-8-12h16Z" fill="#2b2140"/>
      <ellipse cx="150" cy="128" rx="58" ry="60" fill="#ffd24a"/>
      <g clip-path="url(#recap-beeclip)" fill="#2b2140"><rect x="80" y="142" width="140" height="15"/><rect x="80" y="168" width="140" height="15"/></g>
      <g class="owl-eye"><circle cx="128" cy="106" r="14" fill="#2b2140"/><circle cx="172" cy="106" r="14" fill="#2b2140"/>
        <circle cx="133" cy="101" r="4.5" fill="#fff"/><circle cx="177" cy="101" r="4.5" fill="#fff"/></g>
      <circle cx="108" cy="124" r="8" fill="#ff9d7a" opacity=".8"/><circle cx="192" cy="124" r="8" fill="#ff9d7a" opacity=".8"/>
      <path d="M139 124q11 11 22 0" stroke="#2b2140" stroke-width="3.5" fill="none" stroke-linecap="round"/>
    </g>
    <!-- 6 · the capybara: The Own-Pacer, unbothered, an orange on its head -->
    <g id="recap-ch-capy">
      <rect x="40" y="181" width="220" height="9" rx="4.5" fill="#0f5a2c"/>
      <rect x="82" y="104" width="136" height="84" rx="40" fill="#a8734a"/>
      <ellipse cx="103" cy="74" rx="12" ry="10" fill="#7d5233"/><ellipse cx="197" cy="74" rx="12" ry="10" fill="#7d5233"/>
      <rect x="90" y="68" width="120" height="88" rx="36" fill="#b98557"/>
      <rect x="116" y="112" width="68" height="42" rx="19" fill="#d3a379"/>
      <ellipse cx="139" cy="126" rx="4" ry="5.5" fill="#5a3620"/><ellipse cx="161" cy="126" rx="4" ry="5.5" fill="#5a3620"/>
      <path d="M150 135v6M141 143q9 6 18 0" stroke="#5a3620" stroke-width="2.5" fill="none" stroke-linecap="round"/>
      <path d="M110 100q9-8 18 0M172 100q9-8 18 0" stroke="#2b1a10" stroke-width="4.5" fill="none" stroke-linecap="round"/>
      <circle cx="150" cy="56" r="16" fill="#ff9a2e"/><circle cx="145" cy="51" r="4" fill="#ffc37a"/>
      <path d="M150 42q9-12 19-5q-9 10-19 5Z" fill="#d8f25c"/>
      <ellipse cx="122" cy="186" rx="17" ry="6.5" fill="#7d5233"/><ellipse cx="178" cy="186" rx="17" ry="6.5" fill="#7d5233"/>
    </g>
  </defs>
</svg>
`;

/** The app's mark on its blue tile, and the partner's on white. */
export const LOGO = `<svg><use href="#recap-eplus"/></svg>`;
export const PARTNER = `<img src="${ganesaSpace}" alt="">`;

/** A type's card: which character, the sky's color and its sun or moon, stars or clouds, and the card's two tones. */
export const TYPE_LOOK: Record<RecapType, { art: string; sky: string; orb: string; stars: number; clouds: number; c1: string; c2: string }> = {
  night: { art: "owl", sky: "#2c2296", orb: "#fff3d0", stars: 1, clouds: 0, c1: "#241b86", c2: "#0c0b2c" },
  racer: { art: "hare", sky: "#c4215a", orb: "#ffd24a", stars: 0, clouds: 0.5, c1: "#8a1140", c2: "#1f0613" },
  early: { art: "rooster", sky: "#ff7a4d", orb: "#fff4b8", stars: 0, clouds: 1, c1: "#b8431f", c2: "#2a0f08" },
  regular: { art: "cat", sky: "#e3ac1c", orb: "#fffbe0", stars: 0, clouds: 1, c1: "#8a6408", c2: "#1f1603" },
  steady: { art: "bee", sky: "#2a6fe0", orb: "#fff6c9", stars: 0, clouds: 1, c1: "#1a4bb0", c2: "#08173a" },
  "own-pace": { art: "capy", sky: "#2f9e58", orb: "#fff8d6", stars: 0, clouds: 1, c1: "#176a37", c2: "#06200f" },
};

/** The type's character under its sky, as the top of a card. */
export const typeArt = (type: RecapType, more = "") =>
  `<svg class="art" viewBox="0 0 300 210" preserveAspectRatio="xMidYMid slice"${more}><use href="#recap-artbg"/><use class="who" href="#recap-ch-${TYPE_LOOK[type].art}"/></svg>`;

/** Paints a card or a poster in the type's colors. */
export function dress(el: HTMLElement, type: RecapType): void {
  const look = TYPE_LOOK[type];
  for (const key of ["c1", "c2", "sky", "orb", "stars", "clouds"] as const) el.style.setProperty(`--${key}`, String(look[key]));
}

const SHAPES = [
  '<path d="M0 0H1A1 1 0 0 1 0 1Z"/>',
  '<path d="M0 0H1A1 1 0 0 1 0 1Z"/>',
  '<path d="M0 0H1A.5 .5 0 0 1 0 0Z"/>',
  '<circle cx=".5" cy=".5" r=".36"/>',
  '<circle cx=".5" cy=".5" r=".15"/>',
  '<path d="M0 0H1L0 1Z"/>',
  '<path d="M0 .12H1V.32H0ZM0 .56H1V.76H0Z"/>',
];

/** A course's cover: a grid of tiles in tones of its hue, always the same for the same code. */
export function cover(course: CourseLook, n = 4): string {
  const r = rng(hash(course.code));
  const h = course.hue;
  const tone = [`oklch(.88 .08 ${h})`, `oklch(.72 .17 ${h})`, `oklch(.52 .21 ${h})`, `oklch(.31 .13 ${h})`, "oklch(.96 .035 95)"];
  let out = "";
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++) {
      const bg = [1, 2, 2, 3, 3, 0][(r() * 6) | 0];
      let fg: number;
      do fg = [0, 1, 2, 3, 4, 4][(r() * 6) | 0];
      while (fg === bg);
      const shape = SHAPES[(r() * SHAPES.length) | 0];
      const turn = ((r() * 4) | 0) * 90;
      out += `<g transform="translate(${x} ${y})"><g class="tl2" style="--d:${x + y}"><rect width="1.02" height="1.02" fill="${tone[bg]}"/><g transform="rotate(${turn} .5 .5)" fill="${tone[fg]}">${shape}</g></g></g>`;
    }
  return `<svg viewBox="0 0 ${n} ${n}" preserveAspectRatio="xMidYMid slice" aria-hidden="true">${out}</svg>`;
}

/** A cover in its rounded frame. */
export const cv = (course: CourseLook) => `<div class="cv">${cover(course)}</div>`;

/** A row of covers long enough to loop across the card, whatever the number of courses. */
export function tiles(courses: readonly CourseLook[], from: number): string {
  if (!courses.length) return "";
  return Array.from({ length: Math.max(courses.length, 6) }, (_, i) => cv(courses[(i + from) % courses.length])).join("");
}
