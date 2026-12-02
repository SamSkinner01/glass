# Fix the sales report

The package below reads sales as CSV text and prints a paginated report of the sales per region. Users have reported wrong results. Find and fix the bugs so that everything behaves as described here. Keep all signatures as they are.

The code is split across eight modules:

- `src/csv_reader.gls`: `Record`, `CsvError`, `parse_csv` and `parse_line`.
- `src/clean.gls`: `Columns`, `Sale`, `Cleaned`, `find_columns`, `clean`, `to_sale`, `valid_date`, `parse_units` and `parse_amount`.
- `src/regions.gls`: `region_key` and `display_region`.
- `src/stats.gls`: `Group`, `summarize`, `overall` and `average_cents`.
- `src/filters.gls`: `SortBy`, `only_regions`, `sort_groups` and `sort_by`.
- `src/pages.gls`: `page_count` and `paginate`.
- `src/report.gls`: `render`, `row` and `format_cents`.
- `src/main.gls`: `Options`, `build_report`, `parse_args` and the entry point.

## Intended behavior

**Reading CSV.** `parse_csv(text: String) -> Result[List[Record], CsvError]` and `parse_line(line: String) -> Result[List[String], String]`.

- The text is split into lines at `\n` (dropping a trailing `\r`), numbered from 1, counting every line. A line that is empty or only whitespace gives no record; every other line gives a `Record { line, fields }`.
- A line is split into fields at commas. A field whose first character is `"` is quoted: it ends at the next `"` that isn't doubled, and inside it `""` stands for one `"` and commas are ordinary characters. A `"` anywhere else in a field is an ordinary character, as in `Monitor 27" 4K`. Fields are not trimmed, and an empty line is one empty field.
- `parse_line` fails with `"unclosed quote"` when a quoted field doesn't end, and with `"text after closing quote"` when a closing quote is followed by anything but a comma or the end of the line. `parse_csv` returns the first failure as `CsvError { line, reason }`.

**Columns.** `find_columns(header: List[String]) -> Result[Columns, String]`. The first record is the header. The columns `date`, `region`, `units` and `amount` are required, matched by name after trimming and lowercasing; the first match wins and other columns are ignored. `Columns` holds their positions and `fields`, the header's number of fields. A missing column gives ``"missing column `NAME`"`` for the first one missing, in the order date, region, units, amount.

**Rows.** `clean(rows: List[Record], columns: Columns) -> Cleaned` and `to_sale(row: Record, columns: Columns) -> Option[Sale]`.

- `to_sale` returns `None`, so that the row is skipped, if the row doesn't have `columns.fields` fields or if, after trimming each field, the date isn't valid (`valid_date`), the region is empty, or the units (`parse_units`) or the amount (`parse_amount`) aren't valid. Otherwise it returns `Sale { line, date, region, units, cents }` with the trimmed date and the trimmed region as written.
- `valid_date(text)`: `YYYY-MM-DD` (4, 2 and 2 digits), with a month from 01 to 12 and a day from 01 to 31.
- `parse_units(text)`: 1 to 6 digits and nothing else, with a value from 1 to 100000.
- `parse_amount(text)`: an optional leading `$`; then, with every comma removed, 1 to 9 digits, optionally followed by `.` and one or two digits. The result is in cents and must be above zero: `"$1,200.5"` is 120050.
- `clean` returns the sales in file order, and in `skipped` the line numbers of the skipped rows in file order.

**Regions.** `region_key(name: String) -> String`, `display_region(key: String) -> String` and `only_regions(sales: List[Sale], wanted: List[String]) -> List[Sale]`.

- Two region names are the same region when their keys are equal. The key is the name lowercased, without leading and trailing whitespace, and with every run of whitespace inside it replaced by one space: `" North   EAST "` and `"north east"` both have the key `"north east"`. `display_region` capitalizes the first letter of each word of a key, giving `"North East"`.
- `only_regions` keeps, in order, the sales whose region is the same region as one of `wanted`. With `wanted` empty it keeps every sale.

**Figures.** `summarize(sales: List[Sale]) -> List[Group]`, `overall(sales: List[Sale]) -> Group` and `average_cents(total: Int, count: Int) -> Int`.

- `summarize` makes one `Group` per region, in order of first appearance, with `region` = `display_region` of the key, `orders` = the number of sales, `units` and `total_cents` = their sums, and `average_cents` = `average_cents(total: total_cents, count: orders)`.
- `overall` gives the same figures for all the sales together, with `region` = `"All regions"`.
- `average_cents(total, count)` is `total / count` rounded to the nearest whole number, with halves rounded up (`total` is never negative), and 0 when `count` is 0. For example 2001 / 2 = 1000.5 rounds to 1001, and 2000 / 3 rounds to 667.

**Order.** `sort_groups(groups: List[Group], by: SortBy) -> List[Group]` and `sort_by(name: String) -> Option[SortBy]`. `Total`, `Orders` and `Average` put the largest `total_cents`, `orders` or `average_cents` first, with ties in alphabetical order of `region`; `Region` sorts alphabetically by `region`. `sort_by` maps `"total"`, `"orders"`, `"average"` and `"region"` to those variants and anything else to `None`.

**Pages.** `page_count(items: Int, size: Int) -> Int` and `paginate[T](items: List[T], size: Int) -> List[List[T]]`. `items` items fill ⌈items / size⌉ pages of `size`, the last one possibly shorter, and no items still make one empty page. `paginate` splits a list that way, so it never returns an empty page unless the list is empty.

**Report.** `render(groups: List[Group], overall: Group, page_size: Int, skipped: List[Int]) -> String`.

- The groups are split into pages of `page_size` (`paginate`). Each page is a title line (`Sales by region`, then `page N of M` right-aligned to a total width of 54), the column headings, a rule, and one row per group. Pages are separated by an empty line. After the last page come a rule, the row for `overall` and, when `skipped` isn't empty, a line like `Skipped lines: 6, 9, 10`. Lines are joined with `\n`, with no newline at the end.
- A row has five columns separated by single spaces: the region left-aligned in 16 characters (a longer name is cut to its first 15 characters followed by `~`), then the orders (6 characters), units (6), total (12) and average (10), right-aligned. Amounts are written by `format_cents` with thousands separators and two decimals, as in `1,234.56`. The headings `Region`, `Orders`, `Units`, `Total` and `Average` are aligned the same way, and the rule is a run of dashes as wide as each column:

```
Sales by region                            page 1 of 2
Region           Orders  Units        Total    Average
---------------- ------ ------ ------------ ----------
North                 2      4     1,210.01     605.01
```

**Putting it together.** `build_report(text: String, options: Options) -> Result[String, String]` parses the CSV (a `CsvError` gives `"line N: REASON"`), takes the first record as the header (`"no header row"` if there is no record) and finds the columns (failing with the missing-column message), cleans the other records, keeps the sales `only_regions` keeps for `options.only`, summarizes them, sorts the groups by `options.sort`, and renders them with `overall` of the kept sales, `options.page_size` and the skipped line numbers.

`parse_args(args: List[String]) -> Result[Options, String]` reads `--page-size N` (a whole number from 1 to 100, default 5, otherwise ``"`--page-size` needs a whole number from 1 to 100"``), `--sort NAME` (by `sort_by`, default `SortBy.Total`, otherwise ``"`--sort` must be total, orders, average or region"``) and `--only REGION`, which may be repeated (``"`--only` needs a region"`` without a value; default: no regions). Any other argument gives ``"unknown option `X`"``.

## Reported problems

1. `build_report` rejects this file with `Err("line 3: unclosed quote")`:

   ```
   date,region,product,units,amount
   2026-03-01,North,Widget,3,30.00
   2026-03-02,West,Monitor 27" 4K,1,329.99
   ```

2. For a file with sales in ten different regions and `page_size: 5`, the report's first title line says `page 1 of 3`, and it has a third page with a title, the headings and a rule but no rows.
3. For this file, the report shows an average of `10.00` for North and for All regions, though the two sales average 10.005:

   ```
   date,region,units,amount
   2026-03-01,North,1,10.00
   2026-03-02,North,1,10.01
   ```

There may be more than one bug behind these reports, and the reports may not show every bug. No capabilities are needed beyond `io`, which `main` already declares. Reply with every file you change, in full.
