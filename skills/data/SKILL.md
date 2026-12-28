---
name: data
description: "Answering questions from data and drawing charts: CSV, Excel, JSON, logs, SQLite or another database. Use it for analysis, cleaning, comparing, statistics, dashboards and reports with numbers."
---

# Working with data

The result is an answer to a question, not a pile of charts. Write the question down first. If there is none, look at the data and suggest two or three it can answer.

1. **Look before you calculate.** Size, columns, types, first and random rows, empty cells, duplicates, smallest and largest value. Never load a whole file into the conversation; read the head and let a script count.
2. **Leave the source alone.** Never change the original file. Write a script that goes from the source to the result, so that it can be run again next month. For databases only read; ask before anything that writes.
3. **Clean openly.** Say how many rows you dropped or changed, and why. Do not fill gaps with invented values.
4. **Calculate, then check it another way.** Do the parts add up to the whole? Does one row worked out by hand match? Did joining tables multiply rows? Compare the row count before and after.
5. **Answer.** The number first, then what it is based on, then what it does not say.

Take what is there: Python with pandas, DuckDB for large files, SQLite, or Node. Small questions need only the standard library.

## Traps
- **Turkish and European files:** separator `;`, decimal comma, `1.234,56`, dates with the day first, encoding `cp1254` or UTF-8 with BOM. Name them all when reading; `1.234` silently becomes 1.234.
- Numbers with leading zeros (postcodes, phone numbers, ids) are text.
- Averages of averages are wrong when groups differ in size. With outliers use the median, and show both if they differ much.
- An unfinished month looks like a fall. Leave it out or mark it.
- Percent and percentage points are different things. Always give the base: "40 % (4 of 10)" says something else than 4,000 of 10,000.
- Two things that move together do not prove a cause.

## Charts
- Change over time: line. Comparing things: bars, sorted, beginning at zero. Share of a whole: one stacked bar; a pie at most for three parts. Relation: points. A single number: write it large, without a chart.
- One message per chart, and the title states it: "Sales fell in March" instead of "Sales by month".
- Never two different scales in one chart. At most five colours; grey for the rest, one colour for what matters. Label lines directly instead of using a legend when there is room.
- Units, period and source under it.

For something to open and pass on, make one HTML file with the data in it and SVG charts; it appears in the preview. Show values when pointing at them, and test it with a phone width. If only a picture is needed, a PNG is enough.

Look at the chart with `browser_screenshot` or `read_file` before you hand it over: overlapping labels, cut-off text, empty charts. Link the result, and name the script that made it.
