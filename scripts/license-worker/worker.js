// Gives a Hanasu Pro or Business license key for a paid Paddle transaction.
//
//   GET /key?transaction=txn_...  ->  { plan, key, seats }
//
// The key is signed like `scripts/license.mjs issue`, so the app checks it offline. The same
// transaction always gives the same key, so a buyer can come back for it later.
//
// Secrets (wrangler secret put): PADDLE_API_KEY, LICENSE_PRIVATE_KEY (the PKCS#8 PEM).
// Variables (wrangler.toml): PRO_PRICE, BUSINESS_PRICE, SITE.

const PADDLE = "https://api.paddle.com";
// A Business key keeps working this long after the paid year, while a renewal goes through.
const GRACE_SECONDS = 14 * 24 * 60 * 60;
const TRANSACTION = /^txn_[a-z0-9]{26}$/;

export default {
  async fetch(request, env) {
    const cors = {
      "Access-Control-Allow-Origin": env.SITE,
      "Access-Control-Allow-Methods": "GET",
      Vary: "Origin",
    };
    const reply = (status, body) =>
      new Response(JSON.stringify(body), {
        status,
        headers: { ...cors, "Content-Type": "application/json", "Cache-Control": "no-store" },
      });
    if (request.method === "OPTIONS") return new Response(null, { headers: cors });
    const url = new URL(request.url);
    if (request.method !== "GET" || url.pathname !== "/key") {
      return reply(404, { error: "Not found." });
    }
    const id = (url.searchParams.get("transaction") || "").trim();
    if (!TRANSACTION.test(id)) {
      return reply(400, { error: "Enter the transaction ID from your Paddle receipt. It starts with txn_." });
    }
    const answer = await fetch(`${PADDLE}/transactions/${id}`, {
      headers: { Authorization: `Bearer ${env.PADDLE_API_KEY}` },
    });
    if (answer.status === 404) {
      return reply(404, { error: "We couldn’t find that transaction. Check the ID in your Paddle receipt." });
    }
    if (!answer.ok) {
      return reply(502, { error: "Paddle didn’t answer. Please try again in a minute." });
    }
    const { data } = await answer.json();
    if (!["paid", "completed"].includes(data.status)) {
      return reply(409, { error: "This payment isn’t finished yet. Please try again in a minute." });
    }
    const item = (data.items || []).find((line) =>
      [env.PRO_PRICE, env.BUSINESS_PRICE].includes(line.price?.id ?? line.price_id),
    );
    if (!item) {
      return reply(404, { error: "That transaction isn’t a Hanasu purchase." });
    }
    const business = (item.price?.id ?? item.price_id) === env.BUSINESS_PRICE;
    const license = { plan: business ? "business" : "pro", order: data.id };
    if (business) {
      const ends = Date.parse(data.billing_period?.ends_at ?? "");
      if (Number.isNaN(ends)) {
        return reply(502, { error: "This subscription has no billing period yet. Please try again in a minute." });
      }
      license.expires = Math.floor(ends / 1000) + GRACE_SECONDS;
    }
    const key = await sign(license, env.LICENSE_PRIVATE_KEY);
    return reply(200, { plan: license.plan, key, seats: item.quantity ?? 1 });
  },
};

async function sign(license, pem) {
  const der = Uint8Array.from(
    atob(pem.replace(/-----[^-]+-----/g, "").replace(/\s+/g, "")),
    (char) => char.charCodeAt(0),
  );
  const privateKey = await crypto.subtle.importKey("pkcs8", der, { name: "Ed25519" }, false, ["sign"]);
  const body = new TextEncoder().encode(JSON.stringify(license));
  const signature = new Uint8Array(await crypto.subtle.sign({ name: "Ed25519" }, privateKey, body));
  return `HANASU-${base64url(body)}.${base64url(signature)}`;
}

function base64url(bytes) {
  let text = "";
  for (const byte of bytes) text += String.fromCharCode(byte);
  return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}
