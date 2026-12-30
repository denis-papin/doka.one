
```yaml
id: IT-F0006
title: Integration tests — Multi-valued tags (creation + listing)
type: integration-test
status: draft
target_flow: DOKA-ITEM-TAGS
related_feature: F0006
naming_prefix: IT-F0006
language: rust
```

# Coverage goal
Behavioural end-to-end validation, **through the public document-server HTTP
API**, that the two existing tag endpoints accept and return a multi-valued (MV)
tag: `POST /tag` creates a `"multi"` tag with its vocabulary, and `GET /tag`
lists it with that vocabulary.

What is asserted (black-box, no SQL inspection, no mocks):

- a `"multi"` tag with a valid vocabulary is created — proves the new type is
  accepted (F0006 capability 1, rule 1);
- a missing, empty, duplicated or blank vocabulary is rejected with
  `BAD_TAG_DEFINITION` — proves the vocabulary is validated (capability 1,
  rule 2);
- a vocabulary on a scalar tag is rejected — proves `predef_values` is reserved
  to MV tags (capability 1, rule 3);
- a rejected tag never appears in the listing — proves validation happens before
  anything is stored;
- the seven scalar types and the unknown-type error behave as before
  (capability 1, rule 5);
- the type is stored in lowercase and the elements are trimmed — proves the
  definition is normalised before it is stored (capability 1, rules 2, 4 and 6);
- the listing shows MV and scalar tags side by side, each with the right
  vocabulary — proves it is stored and read back (capability 1, rule 4;
  capability 2, rules 1 and 2);
- a scalar value cannot be written on an MV tag — proves existing flows refuse
  MV tags cleanly until F0007 (`S7`).

# System under test
The **public document-server HTTP API**. Specifically:

- `document-server` on `localhost:30070`, exercised through
  `doka_cli::request_client::DocumentServerClient::{create_tag, get_all_tag,
  create_item}`;
- `admin-server` on `localhost:30060` for the login round-trip via
  `AdminServerClient::login`.

No mock, no internal SQL inspection — the test only observes what the API
returns.

F0006 adds no endpoint and no client method. The existing signatures are reused:

```rust
pub fn create_tag(&self, request: &AddTagRequest, sid: &str) -> WebResponse<AddTagReply>
pub fn get_all_tag(&self, sid: &str) -> WebResponse<GetTagReply>
```

Only the types they carry gain a field (F0006 `S2`, `S3`):

```rust
// dkdto/src/web_types.rs
pub struct AddTagRequest { /* … */ pub predef_values: Option<Vec<String>> } // NEW
pub struct TagElement    { /* … */ pub predef_values: Option<Vec<String>> } // NEW
```

| Surface exercised                                         | Wire effect                             |
|-----------------------------------------------------------|-----------------------------------------|
| `create_tag` (`tag_type="multi"`, `predef_values=Some(V)`) | `POST /tag` — defines an MV tag         |
| `create_tag` (scalar type, `predef_values=None`)          | `POST /tag` — defines a scalar tag      |
| `get_all_tag`                                             | `GET /tag` — no paging, returns all tags |
| `create_item` with a property on an MV tag                | `POST /item` — must be refused          |

# Test cases

Groups: **A** creation (001–011), **B** listing (012–013), **C** item write
(014).

These conventions apply to every case:

- Tag names come from `generate_random_tag()`, to avoid cross-run collisions on
  the shared customer schema.
- All tests of the run share one customer, so `GET /tag` also returns the tags
  of the other tests. A test looks up **its own tags by name** and never asserts
  the total number of tags.
- "Returns `Err(_)` carrying `X`" means that the `ApiError` has
  `http_error_code == 400` and the same `message` as `dkdto::error_codes::X`.
- "Is not listed" means that no element of `get_all_tag(&session_id)?.tags` has
  that name.
- `default_value` is `None` unless stated otherwise.

---

## TC-F0006-001 — Create an MV tag with a valid vocabulary

**Given**: one random tag name `<color>`.

**Request**: `(<color>, "multi", Some(["BLUE", "GREEN", "RED"]))`.

**When**: `document_server.create_tag(&request, &session_id)`.

**Then**:
1. Returns `Ok(reply)` with `reply.tag_id > 0` — proves `"multi"` is an accepted
   type and a valid vocabulary passes validation (capability 1, rules 1 and 2).

## TC-F0006-002 — MV tag without a vocabulary → rejected

**Given**: one random tag name `<color>`.

**Request**: `(<color>, "multi", None)`.

**When**: `document_server.create_tag(&request, &session_id)`, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. The creation returns `Err(_)` carrying `BAD_TAG_DEFINITION` — proves the
   vocabulary is mandatory for an MV tag (capability 1, rule 2).
2. `<color>` is not listed — proves nothing was stored.

## TC-F0006-003 — MV tag with an empty vocabulary → rejected

**Given**: one random tag name `<color>`.

**Request**: `(<color>, "multi", Some([]))`.

**When**: `document_server.create_tag(&request, &session_id)`, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. The creation returns `Err(_)` carrying `BAD_TAG_DEFINITION` — proves an empty
   list is treated like a missing one, not as "no constraint" (capability 1,
   rule 2).
2. `<color>` is not listed — proves nothing was stored.

## TC-F0006-004 — MV tag with a duplicate element → rejected

**Given**: one random tag name `<color>`.

**Request**: `(<color>, "multi", Some(["RED", "BLUE", "RED"]))`. The duplicates
are not adjacent on purpose.

**When**: `document_server.create_tag(&request, &session_id)`, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. The creation returns `Err(_)` carrying `BAD_TAG_DEFINITION` — proves
   duplicates are rejected, not silently removed, wherever they stand in the
   list (capability 1, rule 2).
2. `<color>` is not listed — proves nothing was stored.

## TC-F0006-005 — MV tag with a blank element → rejected

**Given**: two random tag names, one per request.

**Requests**:

| Request | Vocabulary              | Why it is rejected              |
|---------|-------------------------|---------------------------------|
| 1       | `Some(["RED", ""])`     | empty element                   |
| 2       | `Some(["RED", "   "])`  | element is empty after trimming |

**When**: `create_tag` for each request, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. Both creations return `Err(_)` carrying `BAD_TAG_DEFINITION` — request 2
   proves the element is trimmed before its length is checked (capability 1,
   rule 2).
2. Neither tag is listed — proves nothing was stored.

## TC-F0006-006 — Vocabulary on a scalar tag → rejected

**Given**: eight random tag names, one per request.

**Requests**:
- `(<tag>, <scalar type>, Some(["S", "M"]))` for each of the seven scalar types:
  `text`, `bool`, `int`, `decimal`, `date`, `datetime`, `link`;
- `(<tag>, "text", Some([]))`, an empty vocabulary.

**When**: `create_tag` for each request, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. All eight creations return `Err(_)` carrying `BAD_TAG_DEFINITION` — proves a
   vocabulary is refused on **every** non-MV type, even when it is empty
   (capability 1, rule 3).
2. None of the eight tags is listed — proves the vocabulary is not dropped to
   create a plain scalar tag instead.

## TC-F0006-007 — Unknown type → still `INCORRECT_TAG_TYPE`

**Given**: one random tag name `<color>`.

**Request**: `(<color>, "multivalue", Some(["RED"]))`.

**When**: `document_server.create_tag(&request, &session_id)`, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. The creation returns `Err(_)` carrying `INCORRECT_TAG_TYPE`, **not**
   `BAD_TAG_DEFINITION` — proves `"multi"` is the only keyword added, and that
   the type is checked before the vocabulary (capability 1, rule 5).
2. `<color>` is not listed — proves nothing was stored.

## TC-F0006-008 — Scalar creation is unchanged

**Given**: seven random tag names, one per scalar type (same list as
TC-F0006-006).

**Requests**: `(<tag>, <scalar type>, None)` for each type.

**When**: `create_tag` for each request, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. All seven creations return `Ok(_)` — proves the vocabulary check does not
   affect scalar types (capability 1, rule 5).
2. Each tag is listed with its own `tag_type` and `predef_values == None` —
   proves the new column stays empty for scalar tags (capability 1, rule 4).

## TC-F0006-009 — `default_value` is ignored on an MV tag

**Given**: one random tag name `<color>`.

**Request**: `(<color>, "multi", Some(["BLUE", "RED"]))` with
`default_value = Some("PURPLE")`, a value outside the vocabulary.

**When**: `document_server.create_tag(&request, &session_id)`, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. The creation returns `Ok(_)` — proves `default_value` is not validated for an
   MV tag (capability 1, rule 4).
2. `<color>` is listed with `default_value == None` — proves the value is not
   stored either (capability 1, rule 4).

## TC-F0006-010 — The type is stored in lowercase

**Given**: two random tag names, one per request.

**Requests**:

| Request | `tag_type` | `predef_values`         | Expected `tag_type` in the listing |
|---------|------------|-------------------------|------------------------------------|
| 1       | `"MULTI"`  | `Some(["BLUE", "RED"])` | `"multi"`                          |
| 2       | `"Text"`   | `None`                  | `"text"`                           |

**When**: `create_tag` for each request, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. Both creations return `Ok(_)` — proves the type is accepted in any letter
   case, as today.
2. Each tag is listed with the lowercase type — proves the canonical keyword is
   stored, for MV and scalar tags alike (capability 1, rule 6).

## TC-F0006-011 — Elements are trimmed, duplicates are case-sensitive

**Given**: three random tag names, one per request.

**Requests**:

| Request | Vocabulary                 | Expected outcome                        |
|---------|----------------------------|-----------------------------------------|
| 1       | `Some([" RED ", "BLUE"])`  | created, listed with `{BLUE, RED}`      |
| 2       | `Some(["RED", " RED "])`   | rejected — same value once trimmed      |
| 3       | `Some(["RED", "red"])`     | created, listed with `{RED, red}`       |

**When**: `create_tag` for each request, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. Request 1 returns `Ok(_)` and its tag is listed with `RED`, without spaces —
   proves the trimmed element is what gets stored (capability 1, rule 4).
2. Request 2 returns `Err(_)` carrying `BAD_TAG_DEFINITION`, and its tag is not
   listed — proves duplicates are compared after trimming (capability 1, rule 2).
3. Request 3 returns `Ok(_)` and its tag is listed with both elements — proves
   the comparison is case-sensitive (capability 1, rule 2).

---

## TC-F0006-012 — MV and scalar tags are listed together

**Given**: two tags created in this test:

| Tag       | `tag_type` | `predef_values` sent             | Expected in the listing                    |
|-----------|------------|----------------------------------|--------------------------------------------|
| `<color>` | `"multi"`  | `Some(["BLUE", "GREEN", "RED"])` | `"multi"`, with `{BLUE, GREEN, RED}`       |
| `<size>`  | `"text"`   | `None`                           | `"text"`, with `None`                      |

**When**: `document_server.get_all_tag(&session_id)`.

**Then**:
1. `<color>` is listed exactly once, with the `tag_id` returned at creation and
   `tag_type == "multi"` — proves MV tags are not hidden (capability 2, rule 2).
2. Its `predef_values` is `Some(_)` and holds exactly `{BLUE, GREEN, RED}`,
   compared as a set because F0006 defines no order — proves the vocabulary is
   stored and returned (capability 1, rule 4; capability 2, rule 1).
3. `<size>` is listed exactly once, with `tag_type == "text"` and
   `predef_values == None` — proves a client can tell the two kinds of tag apart
   (capability 2, rules 1 and 2).

## TC-F0006-013 — Vocabulary with special characters survives the round-trip

**Given**: one MV tag `<label>` whose elements each carry a character that is
risky in a PostgreSQL array or string literal:

| Element       | Risk covered                                       |
|---------------|----------------------------------------------------|
| `bleu foncé`  | space and accent                                   |
| `l'élite`     | `'` ends a SQL string if it is not escaped         |
| `rouge, vif`  | `,` separates array elements                       |
| `{vert}`      | `{` and `}` delimit an array                       |
| `dit "or"`    | `"` delimits a quoted array element                |
| `a\b`         | `\` is the escape character in an array literal    |
| `NULL`        | read as a null element if it is not quoted         |

**When**: `create_tag` with these seven elements, then
`document_server.get_all_tag(&session_id)`.

**Then**:
1. The creation returns `Ok(_)` — proves the vocabulary is safely passed to the
   database; an error would mean the generated SQL is malformed.
2. `<label>` is listed with exactly the same seven elements, compared as a set —
   proves no element was split, merged, altered or lost (capability 1, rule 4;
   capability 2, rule 1).

---

## TC-F0006-014 — Scalar value on an MV tag → rejected

**Given**: one MV tag `<color>` created with `Some(["BLUE", "RED"])`.

**Request**: an `AddItemRequest` with one property that names `<color>` by
`tag_name` and carries `EnumTagValue::Text(Some("RED"))`. The value belongs to
the vocabulary on purpose: only its type is wrong.

**When**: `document_server.create_item(&request, &session_id)`.

**Then**:
1. Returns `Err(_)` carrying `BAD_TAG_FOR_ITEM` — proves a scalar cannot be
   stored on an MV tag, even when the tag is found by name (`S7`).

# Not covered

- **Sorting on an MV tag** (`S7`): `search_item` does not expose `order_tags`.
- **Filtering on an MV tag** (`S7`): see `TC-F0007-024` in
  [IT-F0007](../F0007-tag-multi-value/integration_test_tag_multi_value.md).
- **The script that adds the column for existing customers** (`S4`): the harness
  always creates a new customer.
- **Paging and ordering of `GET /tag`** (capability 2, rule 3): `get_all_tag`
  exposes neither `start_page` nor `page_size`.
- **`search_tags_by_names` / `search_tag_by_name`** (capability 2, rule 4): they
  serve the item and search flows and are not visible through `GET /tag`.
- **Tag-name errors** (`INCORRECT_CHAR_TAG_NAME`, `INCORRECT_LENGTH_TAG_NAME`):
  F0006 does not change them.
- **Item values and `ANY` / `ALL` / `NONE` / `IS` filters**: see
  [IT-F0007](../F0007-tag-multi-value/integration_test_tag_multi_value.md).

# Regression coverage
TC-F0006-002 and TC-F0006-003 replace the former `TC-F0007-020` of
[IT-F0007](../F0007-tag-multi-value/integration_test_tag_multi_value.md), now
removed.

# Test file
All cases live in their own dedicated file
[`doka-api-tests/tests/F0006-mv-tag-creation.rs`](../../doka-api-tests/tests/F0006-mv-tag-creation.rs),
under the module `f0006_mv_tag_creation_tests`, with the `TEST_TO_RUN` list
following the F0003 convention:

| Test case    | Test function                               |
|--------------|---------------------------------------------|
| TC-F0006-001 | `t10_f0006_create_multi_tag`                |
| TC-F0006-002 | `t20_f0006_reject_missing_vocabulary`       |
| TC-F0006-003 | `t30_f0006_reject_empty_vocabulary`         |
| TC-F0006-004 | `t40_f0006_reject_duplicate_element`        |
| TC-F0006-005 | `t50_f0006_reject_blank_element`            |
| TC-F0006-006 | `t60_f0006_reject_vocabulary_on_scalar`     |
| TC-F0006-007 | `t70_f0006_unknown_type_unchanged`          |
| TC-F0006-008 | `t80_f0006_scalar_creation_unchanged`       |
| TC-F0006-009 | `t90_f0006_default_value_ignored`           |
| TC-F0006-010 | `t100_f0006_type_stored_lowercase`          |
| TC-F0006-011 | `t110_f0006_elements_trimmed`               |
| TC-F0006-012 | `t120_f0006_list_multi_and_scalar`          |
| TC-F0006-013 | `t130_f0006_vocabulary_special_characters`  |
| TC-F0006-014 | `t140_f0006_reject_scalar_value_on_multi`   |

Each test opens with `Lookup::new("<exact fn name>", TEST_TO_RUN)` and ends with
`lookup.close(); Ok(())`.
