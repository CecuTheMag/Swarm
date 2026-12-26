# 0044 — Your own account, without a mail service

Status: implemented

## Problem

An account exists only by invitation, and nobody without one can ask for it: the sign-in
page says "ask your administrator". Someone who forgets the password needs the operator to
run a command on the server. Nobody can change their name or password, or leave.

There is no mail service. Nothing here may depend on one; when there is one, it will only
carry the same links.

## What

1. **Asking.** „Поискай достъп“ and „Забравена парола“ on the sign-in page: an e-mail, a
   name, and a line about who asks. The answer is always the same, whether or not there is
   such an account, so the page cannot be used to find out who has one. One open request per
   e-mail; at most 200 in all; a request is deleted after 30 days. The platform admin can
   switch asking off (flag `access_requests`).
2. **Answering.** The administration page lists the requests. One button makes a one-time
   link, with the text to send next to it: an invitation for someone new, a link for a new
   password for someone who already has an account. The server decides which.
3. **A link for a new password** works once, for 48 hours; a newer one replaces it. It shows
   whose account it is, sets the password, ends every session of the account and signs in.
   The platform admin can make one for any account, also without a request.
4. **„Моят профил“:** the name, a new password (asks for the current one, ends the other
   sessions), signing out everywhere else, and deleting the account (asks for the password).
5. **Deleting** removes the account, its memberships, sessions, links and requests. Networks,
   jobs and schools stay with their network, without the name. It is refused while the
   account is a network's only owner, naming the networks, and for the only platform admin.

Tokens are 256 random bits, stored only as hashes, as invitations are.

## Acceptance

- Someone without an account asks; the admin sees it, makes a link; the link creates the
  account and signs in. The same for a forgotten password.
- Asking answers alike for an e-mail with and without an account, and refuses the 201st.
- A password link works once, not after 48 hours, not after a newer one; afterwards the old
  password and every old session are refused.
- Changing the password needs the current one, and wrong ones count towards the sign-in
  limit. The session it was changed from stays signed in.
- An only owner cannot delete the account until the network is handed over or deleted.
- Another site cannot send any of these requests (Origin), and only a platform admin sees
  requests or makes links.
