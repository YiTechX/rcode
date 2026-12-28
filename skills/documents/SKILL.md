---
name: documents
description: Reading, creating and changing Word, Excel, PowerPoint and PDF files. Use it whenever a .docx, .xlsx, .pptx or .pdf is given or wanted, such as a report, a table with formulas, slides or a form.
---

# Word, Excel, PowerPoint and PDF

Write changes to a new file unless the user wants the original replaced. Put helper scripts into a temporary folder and delete them when you are done.

## Tools
Python with four packages does nearly everything. Look first (`python3` on macOS and Linux, `python` or `py` on Windows):
`python3 -c "import docx, openpyxl, pptx, pypdf"`
If something is missing, use a virtual environment so that the system stays clean:
`python3 -m venv .venv-docs`, then `.venv-docs/bin/pip install python-docx openpyxl python-pptx pypdf` (`.venv-docs\Scripts\pip` on Windows).
Without Python, say what is missing. To only read a file: .docx, .xlsx and .pptx are zip archives with XML inside.

## Reading
- Word, in the order of the document: `for b in Document(p).iter_inner_content()` gives paragraphs and tables.
- Excel: `load_workbook(p, data_only=True)` gives results, without `data_only` the formulas. Look at `ws.dimensions` and the first 15 rows before you print more.
- PDF: `PdfReader(p).pages[0].extract_text()`. If that is empty, the pages are scanned pictures and need text recognition (`ocrmypdf`); tell the user.
- Long files: save the text to a file and use `search` instead of printing all of it.

## Word
- Use styles (`Heading 1`, `List Bullet`, `Table Grid`) and set fonts on the style, not on every paragraph. Paper size A4, or Letter in North America.
- When filling in a template, change `run.text`, not `paragraph.text`, which loses the formatting. One word may be split over several runs, so print them first.

## Excel
- Numbers as numbers and dates as dates, with a `number_format`. Values people will change get their own cells; everything calculated is a formula.
- Formulas always use English names and commas: `=SUM(B2:B9)`, `=IF(A1>0,1,0)`.
- Bold header, `ws.freeze_panes = 'A2'`, `ws.auto_filter.ref = ws.dimensions`, column widths that fit.
- openpyxl does not calculate. Work out the important results in Python as well and compare them after converting with LibreOffice.
- Saving an existing file with openpyxl drops shapes and some charts. Macros stay only with `keep_vba=True`. Warn the user if the file has any.

## PowerPoint
- One message per slide, written as a full sentence in the title. Few words, at least 18pt, the details go into the notes.
- Use the layouts and placeholders of the template. A new file starts as 4:3: set `prs.slide_width, prs.slide_height = Inches(13.333), Inches(7.5)`.
- Charts as real charts (`shapes.add_chart`), so that they can be edited.

## PDF
- To create one, write an HTML page with `@page { size: A4; margin: 18mm }` and print it with the installed browser, using full paths:
  `chrome --headless --no-pdf-header-footer --print-to-pdf=/full/path/out.pdf file:///full/path/in.html`
  Windows: `& "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" …`, macOS: `"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" …`
- Merge, split and rotate with `PdfWriter`, and fill in forms with `update_page_form_field_values`.

## Check it
Open the result again with code: number of pages, sheets, headings, totals. If LibreOffice is there, look at it too: `soffice --headless --convert-to pdf file.docx`, then `pdftoppm -r 60 -png file.pdf page`, and open the picture with `read_file`. If that was not possible, say that you did not see it.
