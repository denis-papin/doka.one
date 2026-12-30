# Doka filter syntax — DFS 2.0 (draft)

> **Status: draft.** DFS 2.0 extends DFS 1.0 for Doka « The Spirit Within ». The DFS 1.0 rules (§2 to §7) are unchanged and remain what `main` implements today. The new parts (§1, §8, §9 and the 2.0 rows of §10 and §11) are **not implemented yet**.
> **Sources:** DFS 1.0 (this file, before 2.0); the design discussion [dfs-2.0-doka-recherche-vectorielle.md](../../wiki/the%20spirit%20within/dfs-2.0-doka-recherche-vectorielle.md) (§7 to §9); the search engine design [05_xdb.md](../../wiki/the%20spirit%20within/05_xdb.md) (§6).

A DFS query selects items and orders them. It is used in `doka-cli item search -f "<query>"` and in the search API. It has two parts, both optional:

- a **filter**: a boolean expression made of **conditions** — `attribute operator value` — combined with `AND` / `OR` and grouped with parentheses. It decides **which** items are kept;
- a **`SORT BY` clause**: it decides **in which order** they are returned, either by tag value or by closeness of meaning (`meaning("…")`).

**What is new in 2.0**

| Feature | Where |
|---|---|
| `SORT BY` clause, after the filter | §1, §9 |
| Sort by tag value, `ASC` / `DESC` | §9.1 |
| Sort by closeness of meaning: `SORT BY meaning("…")` (vector search) | §9.2 |
| Full-text condition `text ~ "…"` | §8 |
| `text ~` only allowed at the top level of the filter, joined by `AND` | §8.2 |

## Part 1 — Pure definition

### 1. Query structure

```
query     := filter? ( SORT BY criterion ( "," criterion )* )?
criterion := attribute ( ASC | DESC )?
           | meaning( "<free text>" )
```

- At least one of the two parts must be present. An empty query is a syntax error.
- The filter alone: the items that match, in the default order (§9.3).
- `SORT BY` alone: all items, in the requested order.
- `SORT BY`, `ASC`, `DESC` and `meaning` are case-insensitive keywords, like `AND` / `OR`.

The filter is a **boolean** expression: each item is in or out. `meaning("…")` is **not** a condition: it does not decide whether an item is kept, only how close it is to the text. That is why it lives in `SORT BY` and never in the filter.

Examples:

```
(contract == TRUE) AND (country == "FR")
(contract == TRUE) SORT BY due_date DESC
SORT BY meaning("résiliation anticipée du bail")
(contract == TRUE) AND text ~ "résiliation" SORT BY meaning("résiliation anticipée du bail")
```

### 2. Data types

A value in a condition is always one of three types.

| Type    | Literal syntax                 | Examples                              |
|---------|--------------------------------|---------------------------------------|
| Integer | bare decimal digits            | `10`, `40`, `2001`                    |
| String  | double-quoted text             | `"bonjour"`, `"FR"`, `"2001-01-01"`   |
| Boolean | `TRUE` / `FALSE` (uppercase)   | `TRUE`, `FALSE`                       |

Notes:

- There is no `NULL` / missing value — every condition must supply a value.
- Dates are written as strings in ISO 8601 form (`"YYYY-MM-DD"`) and compared
  lexicographically. There is no dedicated date type.
- A literal `"`, `%` or `#` inside a quoted value must be written with a
  hash escape (`#"`, `#%`, `##`) — see §7.

### 3. Operators by type

Eight comparison operators are recognised. The matrix below shows which value
types each one accepts.

| Operator | Aliases | Integer | String | Boolean | Meaning            |
|----------|---------|:-------:|:------:|:-------:|--------------------|
| `==`     |         |   ✔     |   ✔    |   ✔     | equal              |
| `!=`     |         |   ✔     |   ✔    |   ✔     | not equal          |
| `>`      |         |   ✔     |   ✔    |         | greater than       |
| `>=`     | `=>`    |   ✔     |   ✔    |         | greater or equal   |
| `<`      |         |   ✔     |   ✔    |         | less than          |
| `<=`     | `=<`    |   ✔     |   ✔    |         | less or equal      |
| `LIKE`   |         |         |   ✔    |         | pattern match (`%`)|
| `~`      |         |         |   ✔    |         | **2.0** — full-text match, only with the attribute `text` (§8) |

- A single `=` is **not** valid — use `==`.
- `LIKE` is the **only** operator that interprets meta-characters in its value.
- Order comparisons (`>`, `>=`, `<`, `<=`) on strings are lexicographic — this
  is what makes date-as-string comparisons work.

### 4. Logical operators and grouping

- `AND` and `OR` are the only logical operators. They are case-insensitive
  keywords (`AND`, `and`, `And` all parse).
- There is **no `NOT` operator**. Express negation by choosing the opposite
  comparison (typically `!=`).
- Parentheses `( ... )` group logical expressions and may be nested freely.
- **Precedence:** `AND` binds tighter than `OR`. The expression

  ```
  age < 40 OR age > 21 AND detail == "bonjour"
  ```

  is parsed as

  ```
  (age < 40) OR ( (age > 21) AND (detail == "bonjour") )
  ```

  Use explicit `()` whenever you want a different grouping.
- **2.0:** a full-text condition `text ~ "…"` cannot appear under an `OR` (§8.2).

### 5. Attribute names

Attribute names are made of letters, digits and underscores: `[a-zA-Z0-9_]`.
No spaces, no dashes, no dots. Valid examples: `age`, `attribut1`,
`birthdate`, `country`, `tag_name_1`.

Whitespace around the comparison operator is optional — `age<40`, `age < 40`
and `age <40` are all accepted.

**2.0:** `text` followed by `~` always means the item's full text (§8). With any other operator, `text` is an ordinary tag name: `text == "abc"` compares the tag named `text`.

### 6. Meta-characters

| Char    | Role                                                                    |
|---------|-------------------------------------------------------------------------|
| `"`     | Delimits a string literal. Required for every string value, including dates. No escape syntax. |
| `%`     | Wildcard — **only legal as a bare character inside a string used with `LIKE`**, where it matches zero or more characters. Example: `name LIKE "den%"`. A literal `%` (anywhere, including inside a `LIKE` value) must be written `#%`. A bare `%` outside a `LIKE` value is a syntax error (`InvalidEscapeSequence`). |
| `(` `)` | Logical grouping (see §4). **2.0:** also delimit the argument of `meaning(…)`. |
| `#`     | Escape prefix inside a string literal — see §7. Has no meaning outside a string literal. |
| `~`     | **2.0** — full-text operator (§8). |
| `,`     | **2.0** — separates the criteria of `SORT BY` (§9). |

### 7. Escaping in text constants

Inside a string constant `"abcd"`, three characters are forbidden as
literals because they collide with the filter syntax or with the SQL
wildcard. They must be escaped with a leading `#`:

| Character | Why it's forbidden            | Escape sequence |
|-----------|-------------------------------|-----------------|
| `"`       | Ends the string literal       | `#"`            |
| `%`       | `LIKE` wildcard               | `#%`            |
| `#`       | The escape character itself   | `##`            |

Examples:

- `category == "super #"extra#" player"` — embedded double quotes; the
  string value becomes `super "extra" player`.
- `percent == "less than 10 #%"` — literal `%` (does *not* act as a
  wildcard); the value becomes `less than 10 %`.
- `comment == "see paragraph ##6"` — literal `#`; the value becomes
  `see paragraph #6`.

A `#` inside a string literal **must** be the start of one of the three escape sequences above.
A `#` that is **not** followed by `#`, `%` or `"` is a syntax error (`InvalidEscapeSequence`).
    For example, `"see paragraph #6"` is rejected because the `#` is followed by `6`; the correct form is `"see paragraph ##6"`.
A trailing `#` at the very end of a literal (e.g. `"hello #"`) is also rejected, but as `UnclosedQuote` rather than `InvalidEscapeSequence` — the `#"` is consumed as an escaped quote, so the string is left unterminated.

**2.0:** the same escaping applies to the values of `text ~ "…"` and `meaning("…")`. In both, a bare `%` is a syntax error: there is no wildcard.

### 8. Full-text conditions (2.0)

#### 8.1 Definition

```
text ~ "résiliation"
```

`text ~ "<words>"` is true when the item's text contains the given words. It is a real condition (a boolean), so it belongs to the filter.

- The words are normalised exactly like the indexed text: lower case, accents removed, stemming by language. `"résiliations"` also finds `résiliation`.
- The query language is unknown: the words are normalised for every language active for the customer, and an item matches if it matches in one of them.
- With several words, **all** of them must be present in the text, in any order.
- No wildcard, no phrase search.

#### 8.2 Placement rule

> **A full-text condition is only allowed at the top level of the filter, joined to the rest by `AND`.**

The search engine runs the tag conditions, the full-text conditions and `meaning(…)` as separate sub-queries and intersects their results ([05_xdb.md](../../wiki/the%20spirit%20within/05_xdb.md), §6.1). An `OR` between a full-text condition and a tag condition cannot be expressed this way.

| Query | Valid? |
|---|---|
| `(contract == TRUE) AND text ~ "résiliation"` | ✔ |
| `text ~ "résiliation" AND ((color == "RED") OR (age > 18))` | ✔ — the `OR` is between tag conditions only |
| `text ~ "résiliation" AND text ~ "bail"` | ✔ — same as `text ~ "résiliation bail"` |
| `(color == "RED") OR text ~ "bail"` | ✘ — `text ~` under an `OR` |
| `(contract == TRUE) AND ((age > 18) OR text ~ "bail")` | ✘ — `text ~` nested under an `OR` |

#### 8.3 Full text in the filter, or in `meaning(…)`?

- Use **`text ~`** when the words are a **constraint**: an item that does not contain them must be excluded.
- Use **`meaning(…)`** when the words **describe** what you are looking for: items that use synonyms, other wording or another language must still be found, just ranked lower.

Both can be combined: `text ~` keeps the items that contain the word, and `meaning(…)` ranks them.

### 9. `SORT BY` clause (2.0)

`SORT BY` comes after the filter. It holds one or more **criteria**, separated by commas. The first criterion is the main order; the next ones break ties.

#### 9.1 Sort by tag

```
SORT BY due_date DESC
SORT BY country ASC, age DESC
```

- `ASC` (ascending) is the default; `DESC` is descending.
- The attribute is a tag name (§5). Values are compared by type: numbers as numbers, strings lexicographically, `FALSE` before `TRUE`.
- Items that do not have the tag come **last**, whatever the direction.

#### 9.2 Sort by meaning

```
SORT BY meaning("résiliation anticipée du bail")
```

- The items are ranked by how close their content is to the given text, from the closest to the furthest (vector search).
- `meaning(…)` works across languages and finds synonyms and rewordings.
- `meaning(…)` must be the **only** criterion of `SORT BY`. A similarity score almost never ties, so any criterion after it would never be used; one placed before it would make the meaning rank useless. Any other criterion with `meaning(…)` is a syntax error.
- Only one `meaning(…)` per query.
- `ASC` / `DESC` are not allowed after `meaning(…)`.
- The number of results reachable with `meaning(…)` may be capped (for example 200); see the search API.

#### 9.3 Default order

Without `SORT BY`, items are returned in a stable default order: **creation date, most recent first**. Running the same query twice gives the same order.

### 10. Parenthesis combinations and 2.0 clauses — worked examples

The right-hand column shows the canonical form the server prints for the same
input (see §11). The DFS 1.0 examples come straight from the parser test suite, so the
shapes shown are exact. The 2.0 rows are **draft**.

| Input                                                                 | Canonical form                                                                                  |
|-----------------------------------------------------------------------|-------------------------------------------------------------------------------------------------|
| `(age < 40)`                                                          | `([age<LT>40])`                                                                                 |
| `age < 40 AND (birthdate >= "2001-01-01")`                            | `([age<LT>40]AND[birthdate<GTE>2001-01-01])`                                                    |
| `(age < 40) OR (question == TRUE)`                                    | `([age<LT>40]OR[question<EQ>TRUE])`                                                             |
| `age < 40 OR age > 21 AND detail == "bonjour"`                        | `(([age<LT>40]OR[age<GT>21])AND[detail<EQ>bonjour])` *(implicit precedence)*                    |
| `(attribut3 LIKE "den%")`                                             | `([attribut3<LIKE>den\%\])` — `\%\` is the wildcard; a bare `%` here would mean a literal `%`   |
| `(code LIKE "50#%")`                                                  | `([code<LIKE>50%])` — `#%` is the literal percent (no wildcard); contrast with the row above    |
| `((country == "FR" AND (science >= 40)) OR (lost_in_hell == "TRUE"))` | `(([country<EQ>FR]AND[science<GTE>40])OR[lost_in_hell<EQ>TRUE])`                                |
| `category == "super #"extra#" player"`                                | `([category<EQ>super "extra" player])` — `#"` is unescaped to `"` before the value is printed   |
| `percent == "less than 10 #%"`                                        | `([percent<EQ>less than 10 %])` — `#%` is unescaped to `%`                                      |
| **2.0** `(contract == TRUE) AND text ~ "résiliation"`                 | `([contract<EQ>TRUE]AND[text<MATCH>résiliation])`                                               |
| **2.0** `(contract == TRUE) SORT BY due_date DESC`                    | `([contract<EQ>TRUE]) SORT [due_date<DESC>]`                                                    |
| **2.0** `SORT BY country, age DESC`                                   | `SORT [country<ASC>],[age<DESC>]`                                                               |
| **2.0** `text ~ "bail" SORT BY meaning("fin du contrat")`             | `([text<MATCH>bail]) SORT [<MEANING>fin du contrat]`                                            |

### 11. Canonical / debug form

When the server echoes a filter back — in logs, traces or error messages — it
uses a normalised form, not your original string. Reading it is easy once you
know the conventions:

- A single condition is written `[ attr <OP> value ]`, where `<OP>` is one of
  `EQ`, `NEQ`, `GT`, `GTE`, `LT`, `LTE`, `LIKE`, and **2.0** `MATCH` (for `~`).
- Logical groupings are always **binary** after normalisation: `( X AND Y )` or
  `( X OR Y )`. If your original expression had three or more operands at the
  same level, the server inserts parentheses to make precedence explicit.
- String values appear **without** their surrounding quotes.
- Booleans appear as `TRUE` / `FALSE`.
- For a `LIKE` value, the canonical form distinguishes the wildcard from a
  literal `%`: the wildcard is printed as `\%\`, while any `%` appearing bare
  is a literal percent (it can only be there because the source used `#%`).
  Example: `LIKE "den%"` → `den\%\`, while `LIKE "50#%"` → `50%`.
- **2.0:** the sort clause follows the filter as `SORT` and its criteria, separated by commas: `[attr<ASC>]`, `[attr<DESC>]` (the direction is always printed) or `[<MEANING>text]`.

This is the bridge between what you typed and what the server reports.

---

## Part 2 — Usage

### 12. `doka-cli` filter syntax and escaping

The CLI passes the `-f` argument through to the parser verbatim — it does
**not** strip outer quotes or unescape anything. So two layers of escaping
apply, and they are independent:

1. **Shell layer** — the user wraps the filter in shell-quotes and escapes
   any inner `"` according to the host shell's rules (`\"` in `bash` and
   `cmd.exe`, backtick-quoting in `PowerShell`, etc.). This layer is
   resolved before `doka-cli` even sees the argument.
2. **DFS layer (§7)** — once the parser receives the string, the `#`-prefix
   escape applies: `#"` → `"`, `#%` → `%`, `##` → `#`. Inside a `LIKE`
   value, a bare `%` is still legal and keeps its wildcard meaning.

Example (bash / cmd.exe), combining both layers:

```bash
doka-cli item search -f "(category == \"super #\"extra#\" player\") AND (note == \"see paragraph ##6\")"
```

After the shell strips its own escapes, the parser sees:

```
(category == "super #"extra#" player") AND (note == "see paragraph ##6")
```

and produces the canonical form:

```
([category<EQ>super "extra" player]AND[note<EQ>see paragraph #6])
```

**2.0** example, with a full-text condition and a sort by meaning:

```bash
doka-cli item search -f "(contract == TRUE) AND text ~ \"bail\" SORT BY meaning(\"fin anticipée du contrat\")"
```

### 13. Open points

- Part 2 is still to be completed: query building, CLI usage and error troubleshooting (announced in DFS 1.0).

- The exact error reporting the CLI surfaces when the parser rejects a
  filter (position, error code, hint).
- **2.0:** the error codes for the new rules: `text ~` under an `OR` (§8.2), `meaning(…)` with another criterion or more than once (§9.2), empty query (§1).
- **2.0:** sorting on item fields that are not tags (creation date, name, score). The default order (§9.3) uses the creation date, but there is no syntax for it yet.
- **2.0:** whether `text ~` should accept a phrase (`"…"` inside the value) or an excluded word (`-word`).
- **2.0:** dates (F0005) and multi-valued tags (`ANY`, `ALL`, `NONE`, `IS`, F0006/F0007) are specified in their features and not yet merged into this reference.
- **2.0:** when the full-text condition filters out almost everything, the search may ask the user to confirm or drop it ([05_xdb.md](../../wiki/the%20spirit%20within/05_xdb.md), §6.3 and §6.4). This is a search API behaviour, not a syntax rule.
