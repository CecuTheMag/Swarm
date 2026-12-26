# 0045 — Files people know

Status: implemented

## Problem

A deputy director keeps the plan in Excel, and has to know what "save as CSV" is to bring it
in. The CSV files we give back open in Excel with broken Cyrillic (no byte order mark), and
the timetable's in one column (commas, where a Bulgarian Excel expects semicolons). A
transcript is a bare text file. The QR code for a classroom has to be photographed off a
screen.

## What

1. **Excel in.** „Училища“ takes an `.xlsx` as it is: the first sheet that has the plan's
   headers. Errors name the row as Excel numbers it. The page also gives an empty table with
   the headers and two example rows. CSV saved by an older Excel in Windows-1251 is read too.
2. **Excel out.** The school's plan; the timetable, with a sheet for the classes and one for
   the teachers (a row for each period, a column for each class or teacher) and one row per
   hour for filtering; the answers of a language model.
3. **Word out.** The transcript as `.docx`: the recording's name, its length and language, a
   note that a computer wrote it, then the text with the time of each piece. Subtitles and
   plain text stay.
4. **A poster for the door.** One A4 page with the network's name, a large QR code, the
   address in words and three steps. The browser prints it or saves it as PDF.
5. CSV stays for programs, with a byte order mark and semicolons.

Everything is made and read in the browser; no file goes to the server for this. No new
dependency: an `.xlsx` or `.docx` is a ZIP of XML, and we need a small part of either.

## Safety

A picked file is somebody else's: at most 5 MB, at most 30 MB unpacked (counted while
unpacking, not taken from the header), 5,000 rows and 200 columns read. A cell that begins
with `=` is written as text, never as a formula.

## Acceptance

- A plan written by us, by LibreOffice and by Excel (shared strings, numbers, blank rows)
  reads as the same school; wrong rows are named by their number.
- Files we write open in Excel and in macOS's own reader with the same cells and Cyrillic
  text.
- A ZIP that unpacks without end, a cut file and a file that is no ZIP are refused with a
  sentence that says what to do.
- The poster is one page on A4, and its QR code reads as the join link.
