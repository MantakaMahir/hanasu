"use strict";

// Client-side tokens are public: they can only open a checkout.
const TOKEN = "live_4dea91353fe5989714d2b638def";
const PRICE = "pri_01m9yqgqs1qrg6cwz5rn4qp4ab";
const YEARLY_USD = 29;

const seats = document.getElementById("buy-seats");
const total = document.getElementById("buy-total");
const status = document.getElementById("buy-status");

if (window.Paddle) {
  Paddle.Initialize({
    token: TOKEN,
    checkout: { settings: { displayMode: "overlay", variant: "one-page", theme: "light", locale: "en" } },
    eventCallback(event) {
      if (event.name === "checkout.completed") {
        status.textContent = "Thank you. Your payment went through, and Paddle is emailing your receipt.";
      } else if (event.name === "checkout.error") {
        status.textContent = "Checkout ran into a problem. Please try again, or email us and we’ll help.";
      }
    },
  });
}

seats.addEventListener("input", () => {
  if (seats.validity.valid) total.textContent = `$${(seats.valueAsNumber * YEARLY_USD).toLocaleString("en-US")}`;
});

document.getElementById("buy").addEventListener("submit", (event) => {
  event.preventDefault();
  if (!window.Paddle) {
    status.textContent = "Checkout couldn’t load. Check your connection or ad blocker and reload the page, or email us.";
    return;
  }
  status.textContent = "";
  Paddle.Checkout.open({ items: [{ priceId: PRICE, quantity: seats.valueAsNumber }] });
});

// The − and + buttons next to People.
for (const button of document.querySelectorAll("[data-step]")) {
  button.addEventListener("click", () => {
    const next = Math.min(100, Math.max(1, (seats.valueAsNumber || 1) + Number(button.dataset.step)));
    seats.value = String(next);
    seats.dispatchEvent(new Event("input"));
  });
}
