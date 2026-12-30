
```yaml
id: UT-F0007
title: Unit tests — Multi-value tags (list syntax, wildcard expansion, SQL fragments)
type: unit-test
status: draft
target_flow: DOKA-ITEM-TAGS
related_feature: F0007
naming_prefix: UT-F0007
language: rust
```

# Coverage goal
White-box validation of the parts of [F0007](./F0007.md) that run without a server
or a database, through `cargo test --bin document-server`:

- the list syntax and its errors, in the lexer and the parser (rule 4);
- the check and the expansion of each element against the vocabulary (rule 5);
- the SQL fragment of each operator, boundary inputs and escaping included (rules 6
  and 7);
- the normalisation of a set before it is stored (rule 3).

[IT-F0007](./integration_test_tag_multi_value.md) covers the behaviour through the
HTTP API.

# System under test
The functions are called directly, inside `#[cfg(test)]` modules. No HTTP, no
database.

| Group | Function | File |
|-------|----------|------|
| A — syntax | `analyse_expression`, then `to_canonical_form` | [`filter/mod.rs`](../../document-server/src/filter/mod.rs) |
| B — syntax errors | `analyse_expression` | same |
| C — resolver | `resolve_filter_value_types` | [`type_resolver.rs`](../../document-server/src/filter/type_resolver.rs) |
| D — SQL | `resolve_filter_value_types`, then `build_tag_value_filter` | [`generator.rs`](../../document-server/src/engine/generator.rs) |
| E — operators | `verify_filter_conditions` | same |
| F — writes | the function that checks and normalises a set | [`item.rs`](../../document-server/src/item.rs) |

Two vocabularies serve every test:

- `color`: `BLUE`, `GOLD`, `GREEN`, `RED`, `YELLOW`
- `label`: `50 euros`, `50%`, `IN_PROGRESS`, `INSTALLED`, `dit "or"`, `l'élite`,
  `rouge, vif`

# Test cases

## A — List syntax

In the canonical form, a list is printed as written, without quotes or spaces around
the elements. `\%\` is a wildcard and a bare `%` is a literal percent, as for `LIKE`.

| Test         | Filter                                 | Elements in the AST                                | Canonical form                          |
|--------------|----------------------------------------|----------------------------------------------------|-----------------------------------------|
| UT-F0007-001 | `(color ANY [GREEN, RED])`             | `[Literal("GREEN")]`, `[Literal("RED")]`           | `[color<ANY>[GREEN,RED]]`               |
| UT-F0007-002 | `(color ALL [RED])`                    | `[Literal("RED")]`                                 | `[color<ALL>[RED]]`                     |
| UT-F0007-003 | `(color IS [])` and `(color IS [  ])`  | none                                               | `[color<IS>[]]`                         |
| UT-F0007-004 | `(color NONE[ GREEN ,RED ])`           | `[Literal("GREEN")]`, `[Literal("RED")]`           | `[color<NONE>[GREEN,RED]]`              |
| UT-F0007-005 | `(color ANY [G%, RED])`                | `[Literal("G"), AnySequence]`, `[Literal("RED")]`  | `[color<ANY>[G\%\,RED]]`                |
| UT-F0007-006 | `(color ANY ["GREEN", RED])`           | same as UT-F0007-001                               | `[color<ANY>[GREEN,RED]]`               |
| UT-F0007-007 | `(label ANY ["rouge, vif"])`           | one element, `[Literal("rouge, vif")]`             | `[label<ANY>[rouge, vif]]`              |
| UT-F0007-008 | `(label ANY ["(brun)", "[vert]"])`     | `[Literal("(brun)")]`, `[Literal("[vert]")]`       | `[label<ANY>[(brun),[vert]]]`           |
| UT-F0007-009 | `(label ANY ["dit #"or#"", "n##1"])`   | `[Literal("dit \"or\"")]`, `[Literal("n#1")]`      | `[label<ANY>[dit "or",n#1]]`            |
| UT-F0007-010 | `(label ANY ["50#%"])`                 | `[Literal("50%")]`                                 | `[label<ANY>[50%]]`                     |
| UT-F0007-011 | `(label ANY ["50%"])`                  | `[Literal("50"), AnySequence]`                     | `[label<ANY>[50\%\]]`                   |
| UT-F0007-012 | `(color ANY [%%])`                     | `[AnySequence]`: repeated `%` become one           | `[color<ANY>[\%\]]`                     |

**UT-F0007-013 — a list next to other conditions.** Given
`(color ANY [GREEN, RED]) AND (age > 18 OR color IS [])`, the canonical form is
`([color<ANY>[GREEN,RED]]AND([age<GT>18]OR[color<IS>[]]))`. It proves that a list
counts as a single token for the normaliser (rule 4).

## B — Syntax errors

Each filter must fail in `analyse_expression` with this `FilterErrorCode` (rule 4;
errors table, lexer).

| Test         | Filter                          | `FilterErrorCode`       |
|--------------|---------------------------------|-------------------------|
| UT-F0007-020 | `(color ANY RED)`               | `ListExpected`          |
| UT-F0007-021 | `(color ANY "RED")`             | `ListExpected`          |
| UT-F0007-022 | `(color ANY )`                  | `ListExpected`          |
| UT-F0007-023 | `(color == [RED])`              | `UnexpectedList`        |
| UT-F0007-024 | `(color == ["RED"])`            | `UnexpectedList`        |
| UT-F0007-025 | `(color ANY [RED)`              | `UnclosedList`          |
| UT-F0007-026 | `color ANY [RED`                | `UnclosedList`          |
| UT-F0007-027 | `(color ANY [RED,])`            | `InvalidListElement`    |
| UT-F0007-028 | `(color ANY [,RED])`            | `InvalidListElement`    |
| UT-F0007-029 | `(color ANY [RED,,BLUE])`       | `InvalidListElement`    |
| UT-F0007-030 | `(color ANY [DARK BLUE])`       | `InvalidListElement`    |
| UT-F0007-031 | `(color ANY [foncé])`           | `InvalidListElement`    |
| UT-F0007-032 | `(color ANY ["RED" BLUE])`      | `InvalidListElement`    |
| UT-F0007-033 | `(color ANY ["RED])`            | `UnclosedQuote`         |
| UT-F0007-034 | `(color ANY ["n#1"])`           | `InvalidEscapeSequence` |
| UT-F0007-035 | `(color any [RED])`             | `UnknownFilterOperator` |

**UT-F0007-036 — the position is right.** Given `(color ANY [RED,,BLUE])`,
`char_position` points to the second comma. `doka-cli` uses it to underline the
error.

## C — Resolver

Each test resolves a filter against the vocabularies above and checks the `values` of
each `ResolvedElement` (rule 5).

| Test         | Filter                          | `values`, element by element             | Proves |
|--------------|---------------------------------|------------------------------------------|--------|
| UT-F0007-040 | `(color ANY [G%, RED])`         | `{GOLD, GREEN}`, `{RED}`                 | one entry per element |
| UT-F0007-041 | `(color ANY [%])`               | the whole vocabulary                     | `%` alone matches everything |
| UT-F0007-042 | `(color ANY [%N])`              | `{GREEN}`                                | the pattern covers the whole value |
| UT-F0007-043 | `(color ANY [%L%])`             | `{BLUE, GOLD, YELLOW}`                   | `%` on both sides |
| UT-F0007-044 | `(color ANY [G%N])`             | `{GREEN}`                                | `%` in the middle |
| UT-F0007-045 | `(color ANY [RED%])`            | `{RED}`                                  | `%` also stands for zero characters |
| UT-F0007-046 | `(color ANY [Z%])`              | one element, `{}`                        | an empty expansion is not an error |
| UT-F0007-047 | `(color ANY [])`                | no element                               | `[]` stays different from `[Z%]` |
| UT-F0007-048 | `(label ANY [IN_%])`            | `{IN_PROGRESS}`                          | `_` is not a wildcard |
| UT-F0007-049 | `(color ANY [g%])`              | one element, `{}`                        | letter case counts |
| UT-F0007-050 | `(label ANY ["50%"])`           | `{50 euros, 50%}`                        | wildcard between quotes |
| UT-F0007-051 | `(label IS ["50#%"])`           | `{50%}`                                  | `IS` accepts a literal percent |

Rejected filters:

| Test         | Filter                          | `FilterResolutionError`                             |
|--------------|---------------------------------|-----------------------------------------------------|
| UT-F0007-052 | `(color ANY [PURPLE])`          | `UnknownPredefValue { tag: "color", value: "PURPLE" }` |
| UT-F0007-053 | `(color IS [PURPLE])`           | `UnknownPredefValue`: `IS` checks its literals too  |
| UT-F0007-054 | `(color ANY [red])`             | `UnknownPredefValue`                                |
| UT-F0007-055 | `(color ANY [" RED "])`         | `UnknownPredefValue`: spaces between quotes count   |
| UT-F0007-056 | `(color IS [G%])`               | `WildcardNotAllowed { tag: "color", value: "G%" }`  |

**UT-F0007-057 — a value that is not a list passes through.** Given
`(color == "RED")`, the resolver returns `Ok(_)` and leaves the condition unchanged.
`verify_filter_conditions` then reports the wrong operator (UT-F0007-080).

## D — SQL fragments

Each test checks the exact text returned by `build_tag_value_filter` (rules 6 and 7).

| Test         | Filter                          | SQL fragment |
|--------------|---------------------------------|--------------|
| UT-F0007-060 | `(color ANY [RED, GREEN])`      | `tv.value_multi && ARRAY['GREEN','RED']::text[]` |
| UT-F0007-061 | `(color ANY [G%, GREEN])`       | `tv.value_multi && ARRAY['GOLD','GREEN']::text[]`: no duplicate |
| UT-F0007-062 | `(color ALL [G%, RED])`         | `tv.value_multi && ARRAY['GOLD','GREEN']::text[] AND tv.value_multi && ARRAY['RED']::text[]` |
| UT-F0007-063 | `(color NONE [GREEN, RED])`     | `NOT (tv.value_multi && ARRAY['GREEN','RED']::text[])` |
| UT-F0007-064 | `(color IS [RED, GREEN, RED])`  | `tv.value_multi = ARRAY['GREEN','RED']::text[]` |
| UT-F0007-065 | `(color ANY [])`                | `tv.value_multi = ARRAY[]::text[]` |
| UT-F0007-066 | `(color IS [])`                 | `tv.value_multi = ARRAY[]::text[]` |
| UT-F0007-067 | `(color NONE [])`               | `tv.value_multi <> ARRAY[]::text[]` |
| UT-F0007-068 | `(color ALL [])`                | `TRUE` |
| UT-F0007-069 | `(color ANY [Z%])`              | `tv.value_multi && ARRAY[]::text[]` |
| UT-F0007-070 | `(color NONE [Z%])`             | `NOT (tv.value_multi && ARRAY[]::text[])` |
| UT-F0007-071 | `(color ALL [Z%, RED])`         | `tv.value_multi && ARRAY[]::text[] AND tv.value_multi && ARRAY['RED']::text[]` |
| UT-F0007-072 | `(label ANY ["l'élite"])`       | `tv.value_multi && ARRAY['l''élite']::text[]` |
| UT-F0007-073 | `(label ANY ["dit #"or#""])`    | `tv.value_multi && ARRAY['dit "or"']::text[]` |
| UT-F0007-074 | `(label ANY ["50#%"])`          | `tv.value_multi && ARRAY['50%']::text[]`: no `ESCAPE` clause |

## E — Operators allowed per type

| Test         | Filter                                | Outcome of `verify_filter_conditions` (rule 4) |
|--------------|---------------------------------------|------------------------------------------------|
| UT-F0007-080 | each scalar operator on `color`       | `TagIncompatibleType`                          |
| UT-F0007-081 | each set operator on `color`          | `Ok(())`                                       |
| UT-F0007-082 | each set operator on a tag of type `Text`, `Bool`, `Int` and `Double` | `TagIncompatibleType` |

## F — Normalisation of a written set

Each test gives a value for the tag `color` and checks what would be stored (rule 3).

| Test         | Value sent                           | Outcome               |
|--------------|--------------------------------------|-----------------------|
| UT-F0007-090 | `Multi(Some(["RED", "BLUE", "RED"]))` | `["BLUE", "RED"]`    |
| UT-F0007-091 | `Multi(Some([]))`                    | `[]`                  |
| UT-F0007-092 | `Multi(Some(["RED", "PURPLE"]))`     | error                 |
| UT-F0007-093 | `Multi(Some(["red"]))`               | error                 |
| UT-F0007-094 | `Multi(Some([" RED "]))`             | error                 |
| UT-F0007-095 | `Multi(None)`                        | error                 |

**UT-F0007-096 — writes and filters sort alike.** Store the set
`["IN_PROGRESS", "l'élite", "INSTALLED", "50%"]` for the tag `label`, then build the
SQL of `IS` with the same four values. Both must list them in the same order.
Otherwise `IS` would never match (rules 3 and 6).

# Regression coverage
The existing tests of the filter pipeline (`it_f0001_…`, `it_f0002_…`, `ut_f0005_…`
and the generator tests) must still pass unchanged (rule 8).

# Test files
Each test goes in the `#[cfg(test)]` module of the file that holds the function, and
is named after its id: `UT-F0007-001 ↔ ut_f0007_001_<short_desc>`. The numbers have
gaps between groups, to leave room for new cases.
