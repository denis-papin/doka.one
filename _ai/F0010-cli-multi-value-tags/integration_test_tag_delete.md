
```yaml
id: IT-F0010-API
title: Integration tests — Delete a tag (API)
type: integration-test
status: implemented
target_stream: ITEM-TAGS
related_feature: F0010
naming_prefix: IT-F0010
language: rust
```

# Coverage goal
End-to-end validation, **through the public document-server HTTP API**, that
`DELETE /document-server/tag/<tag_id>` says what it really did:

- an unused tag of any type leaves the tag list — proves the deletion (F0010, rule 4);
- a tag carried by an item is refused — proves the protection (F0010, rule 4);
- a tag removed from its item can be deleted — proves the removal works (F0010,
  rule 14);
- an id that does not exist gets a 404 — proves a typo is not a success (F0010,
  rule 13).

The commands of `doka-cli` are covered separately, by
[IT-F0010-CLI](./integration_test_cli_tags.md).

# System under test
- `document-server` on `localhost:30070`, `admin-server` on `localhost:30060`.
- `doka_cli::request_client::DocumentServerClient::{create_tag, delete_tag, get_all_tag,
  create_item, get_item, delete_item_tag}` and `AdminServerClient::login`.

No mock, no internal SQL inspection: the test only observes what the API returns.

Tag names come from `generate_random_tag()`, to avoid collisions on the shared customer
schema.

# Test cases

## TC-F0010-001 — An unused MV tag is deleted
- **Given**: a `multi` tag with the vocabulary `RED`, carried by no item.
- **When**: `document_server.delete_tag(tag_id, &session_id)`
- **Then**:
  1. The call returns `Ok(_)`.
  2. `get_all_tag` no longer lists the id — proves the deletion (rule 4).

## TC-F0010-002 — An unused scalar tag is deleted, and its name can be used again
- **Given**: an `int` tag, carried by no item.
- **When**: delete it, then create a `multi` tag with the same name.
- **Then**:
  1. `get_all_tag` no longer lists the first id — proves every type is deleted (rule 4).
  2. The creation succeeds with another id — proves the way to correct a tag (rule 4).

## TC-F0010-003 — An id that does not exist is refused
- **Given**: the id `999999999`, never created.
- **When**: `document_server.delete_tag(999_999_999, &session_id)`
- **Then**: 404 `Tag not found` — proves a wrong id is not reported as a success
  (rule 13).

## TC-F0010-004 — Deleting the same tag twice
- **Given**: a `text` tag, already deleted once.
- **When**: delete it again.
- **Then**: 404 `Tag not found` — proves the server looks at what it really deleted
  (rule 13).

## TC-F0010-005 — A tag in use is refused
- **Given**: two `multi` tags, each carried by one item:

  | Item | Set stored | Tag deletable |
  |------|------------|---------------|
  | A    | `{RED}`    | no — the item carries the tag |
  | B    | `{}`       | no — an empty set still counts as carrying the tag |

- **When**: delete each tag, then remove it from its item with `delete_item_tag` and
  delete it again.
- **Then**:
  1. The first deletion returns 423 `Trying to delete an item still in use` — proves the
     protection (rule 4).
  2. The tag is still listed and the item keeps its set — proves nothing changed
     (rule 4).
  3. `delete_item_tag` returns `Ok(_)` and the second deletion succeeds — proves the
     removal really frees the tag (rules 4 and 14).

# Test file
[`doka-api-tests/tests/F0010-tag-delete.rs`](../../doka-api-tests/tests/F0010-tag-delete.rs),
module `f0010_tag_delete_tests`. The `TEST_TO_RUN` list follows the F0003 convention, and
`TC-F0010-001 ↔ t10_…`, …, `-005 ↔ t50_…`.
