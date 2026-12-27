# 0050: short videos in the guide

Status: implemented

Wave 2: "Short videos (under a minute) inside the guide for the four main tasks."

## What

- Three videos: adding a computer, a timetable, a recording to text. Each is in
  the section of the guide that says the same in words, in the language of the page, under a
  minute, without sound: what happens is written below the picture.
- They are recorded, not drawn: a script drives the finished site with real devices and the real
  models (`just videos`, macOS only), so they are made again when the interface changes. The script
  notes where the pointer goes and what is written when; `web/videos/compose.swift` puts them on
  the frames and encodes H.264, which every browser plays, with the system's own encoder.
- Waiting is shown faster, and the picture then says how many times.
- The names are invented; the address is `royak.example`.
- Nothing is downloaded before someone presses play, except the still picture.

The fourth task, texts with AI, has a scene but no video yet: the small model in the browser does
it badly in Bulgarian (docs/measurements.md, 27 December), and a video would promise more than people
get. It comes with the larger model on the lab's computers (Wave 5). Until then the page says so.

## Accepted when

- Every video exists in both languages, is under 60 s and under 4 MB (`videos.spec.ts`).
- They play in Safari's engine from the built site, and the pages still pass spec 0048's check.
- Each has been watched from start to end.
