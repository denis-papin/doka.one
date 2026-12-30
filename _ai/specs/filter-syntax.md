# Doka Filter Syntax (DFS)

The DFS is used to select items in `doka-cli item search -f "<filter>"`
and in the underlying `document-server` search API. A filter is a boolean
expression made of **conditions** — `attribute operator value` — combined with
`AND` / `OR` and grouped with parentheses.

> Part 2 (query building, CLI usage, error troubleshooting) will follow — see §9.

## Part 1 — Pure definition

### 1. Data types

A value in a condition is always one of four types.

| Type    | Literal syntax                 | Examples                              |
|---------|--------------------------------|---------------------------------------|
| Integer | bare decimal digits            | `10`, `40`, `2001`                    |
| String  | double-quoted text             | `"bonjour"`, `"FR"`, `"2001-01-01"`   |
| Boolean | `TRUE` / `FALSE` (uppercase)   | `TRUE`, `FALSE`                       |
| List    | elements between `[` and `]`, separated by `,` | `[RED, GREEN]`, `["bleu foncé", G%]`, `[]` |

Notes:

- There is no `NULL` / missing value — every condition must supply a value.
- Dates are written as strings in ISO 8601 form (`"YYYY-MM-DD"`) and compared
  lexicographically. There is no dedicated date type.
- A literal `"`, `%` or `#` inside a quoted value must be written with a
  hash escape (`#"`, `#%`, `##`) — see §6.
- A list works only with the set operators, on a multi-valued tag — see §2.

#### List elements

| Element | When to use it | Examples |
|---------|----------------|----------|
| Bare    | only unaccented letters, digits, `_`, `-` and `%` | `RED`, `IN_PROGRESS`, `G%` |
| Quoted  | anything else: spaces, accents, `'`, `,`, `[`, `]`, `(`, `)` | `"bleu foncé"`, `"l'élite"`, `"rouge, vif"` |

- `RED` and `"RED"` mean the same.
- Spaces around an element are ignored. Spaces between quotes count.
- An element cannot be missing: `[RED,]` and `[RED,,BLUE]` are syntax errors. `[]`
  is valid.

### 2. Operators by type

Seven operators compare a single value. The matrix below shows which value types
each one accepts.

| Operator | Aliases | Integer | String | Boolean | Meaning            |
|----------|---------|:-------:|:------:|:-------:|--------------------|
| `==`     |         |   ✔     |   ✔    |   ✔     | equal              |
| `!=`     |         |   ✔     |   ✔    |   ✔     | not equal          |
| `>`      |         |   ✔     |   ✔    |         | greater than       |
| `>=`     | `=>`    |   ✔     |   ✔    |         | greater or equal   |
| `<`      |         |   ✔     |   ✔    |         | less than          |
| `<=`     | `=<`    |   ✔     |   ✔    |         | less or equal      |
| `LIKE`   |         |         |   ✔    |         | pattern match (`%`)|

- A single `=` is **not** valid — use `==`.
- `LIKE` is the **only** operator of this matrix that interprets meta-characters in
  its value.
- Order comparisons (`>`, `>=`, `<`, `<=`) on strings are lexicographic — this
  is what makes date-as-string comparisons work.

#### Set operators

Four operators compare the set of a multi-valued tag with a list. They work on
multi-valued tags only, and these tags accept no other operator.

| Operator | The item matches when…                        | Example                    | Wildcard `%` |
|----------|-----------------------------------------------|----------------------------|:------------:|
| `ANY`    | it holds at least one value of the list       | `color ANY [GREEN, RED]`   | ✔            |
| `ALL`    | it holds every value of the list              | `color ALL [GREEN, RED]`   | ✔            |
| `NONE`   | it holds no value of the list                 | `color NONE [GREEN, RED]`  | ✔            |
| `IS`     | its set equals the list, in any order         | `color IS [GREEN, RED]`    |              |

- The operators are uppercase, like `LIKE`.
- A value without wildcard must belong to the vocabulary of the tag. Otherwise the
  search is rejected.
- Letter case and accents count: `red` is not `RED`. This differs from a text tag.
- With `ALL`, one value that matches a pattern is enough for that pattern:
  `ALL [G%, RED]` means "at least one value in `G…`, and `RED`".
- `[]` names the empty set. `IS []` and `ANY []` find the items whose set is empty,
  `NONE []` those whose set is not, and `ALL []` every item that carries the tag.
- An item that does not carry the tag never matches, not even with `NONE`.

### 3. Logical operators and grouping

- `AND` and `OR` are the only logical operators. They are case-insensitive
  keywords (`AND`, `and`, `And` all parse).
- There is **no `NOT` operator**. Express negation by choosing the opposite
  comparison (typically `!=`).
- Parentheses `( ... )` group logical expressions and may be nested freely.
- A filter made of a single condition must be in parentheses: `(age < 40)`.
- **Precedence:** `AND` binds tighter than `OR`. The expression

  ```
  age < 40 OR age > 21 AND detail == "bonjour"
  ```

  is parsed as

  ```
  (age < 40) OR ( (age > 21) AND (detail == "bonjour") )
  ```

  Use explicit `()` whenever you want a different grouping.

### 4. Attribute names

Attribute names are made of letters, digits and underscores: `[a-zA-Z0-9_]`.
No spaces, no dashes, no dots. Valid examples: `age`, `attribut1`,
`birthdate`, `country`, `tag_name_1`.

Whitespace around the comparison operator is optional — `age<40`, `age < 40`
and `age <40` are all accepted.

### 5. Meta-characters

| Char    | Role                                                                    |
|---------|-------------------------------------------------------------------------|
| `"`     | Delimits a string literal. Required for every string value, including dates; optional for a simple list element (§1). A literal `"` must be written `#"`. |
| `%`     | Wildcard — among the scalar operators, **only legal as a bare character inside a string used with `LIKE`**, where it matches zero or more characters. Example: `name LIKE "den%"`. A literal `%` (anywhere, including inside a `LIKE` value) must be written `#%`. A bare `%` in the string of any other scalar operator is a syntax error (`InvalidEscapeSequence`). It is also a wildcard in a list element, with or without quotes. |
| `(` `)` | Logical grouping (see §3).                                              |
| `[` `]` `,` | Delimit a list and separate its elements. Ordinary characters between quotes. |
| `#`     | Escape prefix inside a string literal — see §6. Has no meaning outside a string literal. |

### 6. Escaping in text constants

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
- `label ANY ["50#%"]` — the value `50%`. Without the `#`, `"50%"` would
  match every value that starts with `50`.
- `label ANY ["dit #"or#""]` — the value `dit "or"`.

The same escapes apply between the quotes of a list element. A bare element has no
escape: use quotes.

`_` is never a wildcard. It needs no escape.

A `#` inside a string literal **must** be the start of one of the three escape sequences above. 
A `#` that is **not** followed by `#`, `%` or `"` is a syntax error (`InvalidEscapeSequence`).
    For example, `"see paragraph #6"` is rejected because the `#` is followed by `6`; the correct form is `"see paragraph ##6"`. 
A trailing `#` at the very end of a literal (e.g. `"hello #"`) is also rejected, but as `UnclosedQuote` rather than `InvalidEscapeSequence` — the `#"` is consumed as an escaped quote, so the string is left unterminated.

### 7. Parenthesis combinations — worked examples

The right-hand column shows the canonical form the server prints for the same
input (see §8). The shapes are the exact output of the parser.

| Input                                                                 | Canonical form                                                                              |
|-----------------------------------------------------------------------|---------------------------------------------------------------------------------------------|
| `(age < 40)`                                                          | `[age<LT>40]`                                                                               |
| `age < 40 AND (birthdate >= "2001-01-01")`                            | `([age<LT>40]AND[birthdate<GTE>2001-01-01])`                                                |
| `(age < 40) OR (question == TRUE)`                                    | `([age<LT>40]OR[question<EQ>TRUE])`                                                         |
| `age < 40 OR age > 21 AND detail == "bonjour"`                        | `([age<LT>40]OR([age<GT>21]AND[detail<EQ>bonjour]))` *(implicit precedence)*                |
| `(attribut3 LIKE "den%")`                                             | `[attribut3<LIKE>den\%\]` — `\%\` is the wildcard; a bare `%` here would mean a literal `%` |
| `(code LIKE "50#%")`                                                  | `[code<LIKE>50%]` — `#%` is the literal percent (no wildcard); contrast with the row above  |
| `((country == "FR" AND (science >= 40)) OR (lost_in_hell == "TRUE"))` | `(([country<EQ>FR]AND[science<GTE>40])OR[lost_in_hell<EQ>TRUE])`                            |
| `(category == "super #"extra#" player")`                              | `[category<EQ>super "extra" player]` — `#"` is unescaped to `"` before the value is printed |
| `(percent == "less than 10 #%")`                                      | `[percent<EQ>less than 10 %]` — `#%` is unescaped to `%`                                    |
| `(color ANY [G%, "RED"])`                                              | `[color<ANY>[G\%\,RED]]` — the list is printed as written, without quotes                   |
| `(color ANY [RED]) AND (age > 18)`                                     | `([color<ANY>[RED]]AND[age<GT>18])`                                                         |

### 8. Canonical / debug form

When the server echoes a filter back — in logs, traces or error messages — it
uses a normalised form, not your original string. Reading it is easy once you
know the conventions:

- A single condition is written `[ attr <OP> value ]`, where `<OP>` is one of
  `EQ`, `NEQ`, `GT`, `GTE`, `LT`, `LTE`, `LIKE`, `ANY`, `ALL`, `NONE`,
  `IS`.
- Logical groupings are always **binary** after normalisation: `( X AND Y )` or
  `( X OR Y )`. If your original expression had three or more operands at the
  same level, the server inserts parentheses to make precedence explicit.
- String values appear **without** their surrounding quotes.
- Booleans appear as `TRUE` / `FALSE`.
- For a `LIKE` value, the canonical form distinguishes the wildcard from a
  literal `%`: the wildcard is printed as `\%\`, while any `%` appearing bare
  is a literal percent (it can only be there because the source used `#%`).
  Example: `LIKE "den%"` → `den\%\`, while `LIKE "50#%"` → `50%`.
- A list appears as `[elt,elt]`, without quotes. Wildcards are printed as
  for `LIKE`.

This is the bridge between what you typed and what the server reports.

---

## Part 2 — Usage

### 9. `doka-cli` filter syntax and escaping

The CLI passes the `-f` argument through to the parser verbatim — it does
**not** strip outer quotes or unescape anything. So two layers of escaping
apply, and they are independent:

1. **Shell layer** — the user wraps the filter in shell-quotes and escapes
   any inner `"` according to the host shell's rules (`\"` in `bash` and
   `cmd.exe`, backtick-quoting in `PowerShell`, etc.). This layer is
   resolved before `doka-cli` even sees the argument.
2. **DFS layer (§6)** — once the parser receives the string, the `#`-prefix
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

Same example with a list. Quotes are needed only around `bleu foncé`:

```bash
doka-cli item search -f "(color ANY [\"bleu foncé\", G%]) AND (age >= 18)"
```

Open points still to be defined:

- The exact error reporting the CLI surfaces when the parser rejects a
  filter (position, error code, hint).
