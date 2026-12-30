"use strict";
// In its own block, so it can share the page with home.js.
{

  // Client-side tokens are public: they can only open a checkout.
  const TOKEN = "live_4dea91353fe5989714d2b638def";
  const BUSINESS_PRICE = "pri_01ma496tp6zdbg2crw0xvtctv8";
  const PRO_PRICE = "pri_01ma48hjhqxxfg62h3t1s3m219";
  // Turns a paid transaction into a license key; see scripts/license-worker in the app's repository.
  const KEYS = "https://hanasu-license.gotiq-website.workers.dev";
  const YEARLY_USD = 39;

  const $ = (id) => document.getElementById(id);
  const status = $("buy-status");

  function say(text) {
    status.textContent = text;
    $("key").scrollIntoView({ behavior: "smooth", block: "start" });
  }

  async function showKey(transaction) {
    say("Getting your license key…");
    for (let attempt = 0; attempt < 6; attempt += 1) {
      try {
        const answer = await fetch(`${KEYS}/key?transaction=${encodeURIComponent(transaction)}`);
        const body = await answer.json();
        if (answer.ok) {
          $("key-text").textContent = body.key;
          $("key-box").hidden = false;
          const who = body.plan === "business"
            ? `Hanasu for Business, ${body.seats} ${body.seats === 1 ? "person" : "people"}`
            : "Hanasu Pro";
          say(`Here is your key for ${who}. In Hanasu, open Hanasu Pro in the sidebar and paste it. Before v0.8.1, it’s under Settings. Keep your Paddle receipt: its transaction ID brings this key back.`);
          return;
        }
        // A payment can take a few seconds to finish.
        if (answer.status !== 409) {
          say(body.error);
          return;
        }
      } catch {
        // Try again below.
      }
      await new Promise((resolve) => setTimeout(resolve, 4000));
    }
    say(`Your payment went through, but the key isn’t ready yet. Enter ${transaction} below in a minute, or email mantakamahir@gmail.com.`);
  }

  if (window.Paddle) {
    Paddle.Initialize({
      token: TOKEN,
      checkout: { settings: { displayMode: "overlay", variant: "one-page", theme: "light", locale: "en" } },
      eventCallback(event) {
        if (event.name === "checkout.completed") {
          Paddle.Checkout.close();
          showKey(event.data.transaction_id);
        } else if (event.name === "checkout.error") {
          say("Checkout ran into a problem. Please try again, or email us and we’ll help.");
        }
      },
    });
  }

  function checkout(items) {
    if (!window.Paddle) {
      say("Checkout couldn’t load. Check your connection or ad blocker and reload the page, or email us.");
      return;
    }
    status.textContent = "";
    Paddle.Checkout.open({ items });
  }

  const seats = $("buy-seats");
  seats.addEventListener("input", () => {
    if (seats.validity.valid) $("buy-total").textContent = `$${(seats.valueAsNumber * YEARLY_USD).toLocaleString("en-US")}`;
  });

  $("buy").addEventListener("submit", (event) => {
    event.preventDefault();
    checkout([{ priceId: BUSINESS_PRICE, quantity: seats.valueAsNumber }]);
  });

  $("buy-pro").addEventListener("click", () => checkout([{ priceId: PRO_PRICE, quantity: 1 }]));

  $("find-key").addEventListener("submit", (event) => {
    event.preventDefault();
    showKey($("key-transaction").value.trim());
  });

  $("key-copy").addEventListener("click", async () => {
    await navigator.clipboard.writeText($("key-text").textContent);
    $("key-copy").textContent = "Copied";
  });

  // The − and + buttons next to People.
  for (const button of document.querySelectorAll("[data-step]")) {
    button.addEventListener("click", () => {
      const next = Math.min(100, Math.max(1, (seats.valueAsNumber || 1) + Number(button.dataset.step)));
      seats.value = String(next);
      seats.dispatchEvent(new Event("input"));
    });
  }
}
