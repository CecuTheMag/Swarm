# 0047: every refusal is said plainly

Status: implemented

Wave 2: "Never stuck … Same for every error message."

## What

- The coordinator's API keeps answering in English: programs, the command line and the tests read
  it. The site says each refusal in Bulgarian, with what to do next
  (`web/src/lib/api-text.ts`), through the one function every page already uses, `failureText`.
- No answer at all (no internet, server off), a proxy's HTML error page and the server's own
  failure each have their own sentence; none shows a status line or a parser's error.
- What is not known to the list is still shown, after „Сървърът не прие това:“, so nothing is hidden.

## Accepted when

- A test reads the coordinator's source and fails when a page can receive a message that has no
  Bulgarian sentence. Messages that only programs can cause are listed by name in the test.
- The browser is cut off from the server while a page is open: the page says so in words.
