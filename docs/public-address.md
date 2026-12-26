# Moving to another address

`NAME` is the new domain, without `https://`.

1. Buy the domain. At its DNS, an `A` record for `NAME` to the home connection's address
   (what `dig +short` prints for the old name today). If the provider changes that
   address from time to time, make it a `CNAME` to the old name instead, which
   follows it; a bare domain needs a DNS host that allows that (often called `ALIAS`).
2. Wait until `dig +short NAME` answers with it.
3. ```bash
   just public-address NAME
   ```

   Look at the change, commit, push.
4. Paste the block of `deploy/front-proxy.caddy` over the old one in the Caddyfile of the
   server in front and restart that Caddy. It gets the certificate for the new name by
   itself; keep the old name in the block.
5. `just deploy user@host`: the coordinator accepts devices on both names.
6. ```bash
   just live-check
   ```

7. Release the agent and the desktop app, so new installs use the new name. Installed ones
   go on with the old one. Keep it alive for as long as they are used.
8. Once the competition's documents may change:
   `node scripts/public-address.mjs set NAME --competition`, then build them again.

People sign in once more on the new address, and a browser that lends its power counts as a
new device there: browsers keep both per address.
