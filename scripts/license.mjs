// Creates the signing key for Hanasu licenses and issues license keys.
//
//   node scripts/license.mjs keygen <private-key-file>
//   node scripts/license.mjs issue <private-key-file> <pro|business> <order-id> [expires YYYY-MM-DD]
//
// Keep the private key outside the repository. Anyone who has it can issue licenses.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const [command, file, plan, order, expires] = process.argv.slice(2);
const publicKey = (key) => createPublicKey(key).export({ format: "jwk" }).x;

if (command === "keygen" && file) {
  const { privateKey } = generateKeyPairSync("ed25519");
  // "wx" refuses to replace a key that has already issued licenses.
  writeFileSync(file, privateKey.export({ type: "pkcs8", format: "pem" }), { flag: "wx", mode: 0o600 });
  console.log(`Public key for src/license.rs: ${publicKey(privateKey)}`);
} else if (command === "issue" && file && ["pro", "business"].includes(plan) && order) {
  const license = { plan, order };
  if (expires) {
    const end = Date.parse(`${expires}T23:59:59Z`);
    if (!/^\d{4}-\d{2}-\d{2}$/.test(expires) || Number.isNaN(end)) throw new Error("Write the expiry date as YYYY-MM-DD.");
    license.expires = Math.floor(end / 1000);
  }
  const body = Buffer.from(JSON.stringify(license));
  const signature = sign(null, body, createPrivateKey(readFileSync(file)));
  console.log(`HANASU-${body.toString("base64url")}.${signature.toString("base64url")}`);
} else {
  console.error("Usage: license.mjs keygen <file> | issue <file> <pro|business> <order-id> [YYYY-MM-DD]");
  process.exit(1);
}
