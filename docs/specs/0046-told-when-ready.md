# 0046 — Told when it is ready

Status: implemented

## Problem

A timetable or a transcript takes minutes, sometimes an hour. The person either sits and
watches a bar, or leaves and forgets.

## What

1. **„Кажи ми, когато е готово“** on the page of a running timetable, transcript or text
   job. One tap: the browser asks once whether Рояк may send notifications.
2. When the job ends, well or not, the browser shows a notification that opens its result.
   Any open page of the console does the watching, also in the background; the choice is
   kept in this browser, so moving to another page or reloading does not lose it.
3. The console itself says it too, in a line at the bottom with a link, and in the tab's
   title. That works also where notifications are refused or do not exist (Safari on an
   iPhone, unless the site is on the home screen).
4. It says plainly what it needs: a page of Рояк left open.

Notifications with every page closed need a push service of Google, Apple or Mozilla, which
would learn when a school's jobs end. Not now; e-mail will do it once there is mail.

## Acceptance

- A job that ends while another page of the console is open gives one notification, in one
  of the open tabs, naming the job; a click opens its result.
- With notifications refused, the line at the bottom and the title still say it.
- A job stopped, failed or deleted is said as such, and nothing is asked about it again.
- Nothing asks for permission before the person presses the button.
