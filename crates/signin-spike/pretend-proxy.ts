// The pretend sign-in pages (test/pretend/sign-in-pages.ts) as a loopback HTTP
// proxy, for the signin-spike window: every address goes over plain http, so
// redirects and links are rewritten from https. Also answers the two liveness
// calls (Edunex /login/me, SIX /home). Loopback only; nothing real is reached.
//
//   node crates/signin-spike/pretend-proxy.ts [port]
import { createServer } from "node:http";
import { type CookieJar, PRETEND_SIGN_IN_TOKEN, PretendSignInPages } from "../../test/pretend/sign-in-pages.ts";

const port = Number(process.argv[2] ?? 8788);
const pages = new PretendSignInPages();
const jar: CookieJar = new Map();
const toHttp = (text: string) => text.replaceAll("https://", "http://");
const autoSubmit =
  "<script>setTimeout(()=>{const f=document.forms[0];if(f){const p=f.querySelector('input[type=password]');if(p)p.value='x';f.submit()}},300)</script>";

createServer((req, res) => {
  const pretendHost = req.headers["x-pretend-host"];
  const raw = typeof pretendHost === "string" ? `https://${pretendHost}${req.url}` : (req.url ?? "");
  const address = raw.replace(/^http:\/\//, "https://");
  const url = new URL(address);
  console.error(req.method, address);
  if (url.host === "api-edunex.cognisia.id" && url.pathname === "/login/me") {
    const ok = req.headers.authorization === `Bearer ${PRETEND_SIGN_IN_TOKEN}`;
    res.writeHead(ok ? 200 : 401, { "content-type": "application/json" }).end(ok ? '{"id":1,"code":"19000000"}' : "{}");
    return;
  }
  // The pretend keeps SIX's session in its own jar; the browser gets it too, so cookies_for_url can read it.
  const answer = pages.answer(address, jar);
  const headers: Record<string, string | string[]> = {};
  const six = jar.get("six.itb.ac.id")?.get("khongguan");
  if (url.host === "six.itb.ac.id" && six) headers["set-cookie"] = [`khongguan=${six}; Path=/; HttpOnly`];
  if (url.host === "six.itb.ac.id" && req.headers.cookie && !req.headers.cookie.includes("khongguan=")) jar.get("six.itb.ac.id")?.delete("khongguan");
  if ("location" in answer) {
    res.writeHead(answer.status, { ...headers, location: toHttp(answer.location) }).end();
    return;
  }
  let html = toHttp(answer.html);
  if (answer.saves) {
    const { key, value, afterMs } = answer.saves;
    html = html.replace("</body>", `<script>setTimeout(()=>localStorage.setItem(${JSON.stringify(key)},${JSON.stringify(value)}),${afterMs})</script></body>`);
  }
  if (process.env.AUTO_SUBMIT) html = html.replace("</body>", `${autoSubmit}</body>`);
  res.writeHead(answer.status, { ...headers, "content-type": "text/html; charset=utf-8" }).end(html);
}).listen(port, "127.0.0.1", () => console.error(`pretend sign-in proxy on 127.0.0.1:${port}`));
