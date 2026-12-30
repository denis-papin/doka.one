
```yaml
id: IT-F0010-CLI
title: Integration tests — Multi-valued tags from the command line
type: integration-test
status: implemented
target_stream: ITEM-TAGS
related_feature: F0010
naming_prefix: IT-F0010
language: rust
```

# Coverage goal
End-to-end validation, **through the `doka-cli` program and the public HTTP API**, that a
user can do everything with multi-valued (MV) tags from the command line:

- a tag is created, listed and deleted — proves the `tag` object (F0010, rules 1 to 4);
- a set is written on an item, replaced, emptied and removed — proves the type `multi` in
  the properties (F0010, rules 7, 8 and 14);
- special characters survive — proves the lists are read and printed the same way (F0010,
  rules 5 and 6);
- every failure says why, once, with the right exit code — proves the error handling
  (F0010, rules 9 to 11).

The deletion through the API is covered by
[IT-F0010-API](./integration_test_tag_delete.md).

# System under test
- The `doka-cli` program, built from the same workspace, run as a separate process.
- `document-server` on `localhost:30070`, `admin-server` on `localhost:30060`.
- `DocumentServerClient::get_item`, only to read what the program stored.

No mock, no internal SQL inspection: the test only observes the exit code, what the program
prints, and what the API returns.

Each test has its own configuration and working folder, so the session of the user is never
touched. Tag names come from `generate_random_tag()`, to avoid collisions on the shared
customer schema.

# Test cases

## TC-F0010-011 — Create tags and list them
- **Given**: an open session.
- **When**: create an MV tag, an MV tag with the long options and the type `MULTI`, and an
  `int` tag; then `tag list`.
- **Then**:
  1. The first line shows the id returned by the creation, `type:multi` and the three
     values — proves the vocabulary is stored and shown (rules 2 and 3).
  2. The second one ends with `type:multi` and `values:[S]` — proves the long options work
     (rule 1).
  3. The `int` tag shows no vocabulary (rule 3).

## TC-F0010-012 — The life of a set on an item
- **Given**: an MV tag with the vocabulary `BLUE`, `GREEN`, `RED`.
- **When / Then**, in order:

  | Command | Set of the item | Proves |
  |---------|-----------------|--------|
  | `item create -p "(<tag>:[RED, BLUE, RED]:multi)"` | `{BLUE,RED}` | a set is written (rule 7) |
  | `item search -f "(<tag> ANY [RED])"` | unchanged, the item is found | the set can be searched |
  | `item tag -u "(<tag>:[GREEN]:MULTI)"` | `{GREEN}` | `-u` replaces the whole set (rule 7) |
  | `item tag -u "(<tag>:[]:multi)"` | `{}` | an empty set keeps the tag (rule 7) |
  | `item tag -d "<tag>"` | the tag is gone | `-d` removes the tag (rule 14) |

## TC-F0010-013 — Special characters survive
- **Given**: a vocabulary with a space, an accent, a comma, brackets, `%`, `:`, `#` and `"`.
- **When**: create the tag, take the list printed by `tag list`, and give it back to create
  a second tag and an item.
- **Then**:
  1. The second tag shows the same list — proves the printed vocabulary is valid (rule 5).
  2. The item holds the original values — proves no character is lost (rules 6 and 8).

## TC-F0010-014 — Delete tags
- **Given**: an unused MV tag, an unused `int` tag, and an MV tag carried by one item.
- **When**: delete each of them; then `item tag -d`, and delete the third one twice.
- **Then**:
  1. The unused tags leave `tag list` (rule 4).
  2. The tag in use: exit code 132, `Trying to delete an item still in use`, and it is
     still listed (rule 4).
  3. Once removed from the item, it is deleted. The second time: exit code 132,
     `Tag not found` (rule 13).

## TC-F0010-015 — Syntax errors
- **When**: `tag create -v "[BLUE, RED,]"`; then a property with an open quote, with
  `item create` and `item tag -u`.
- **Then**:
  1. Exit code 130; the message is printed once, with the caret under the `]` (rules 9
     and 10). The tag is not created.
  2. Exit codes 90 and 101, `Missing closing quote` — proves the value is not stored as a
     text (rule 8). The item keeps its set.

## TC-F0010-016 — Refusals of the server
- **Then**: the message of the server is printed once (rules 2 and 9).

  | Command | Exit code | Message |
  |---------|:---------:|---------|
  | a value outside the vocabulary | 90 | `Bad tag definition` |
  | `multi` without `-v` | 130 | `Incorrect predefined values for the tag` |
  | `-v "[RED, RED]"` | 130 | `Incorrect predefined values for the tag` |
  | `-t text` with `-v` | 130 | `Incorrect predefined values for the tag` |
  | `-t colour` | 130 | `Incorrect tag type` |

## TC-F0010-017 — No session
- **Given**: an empty working folder.
- **When**: `tag list`, `tag delete` and `item create`.
- **Then**: `No open session. Run "doka-cli session login" first.`, with the exit code of
  each command: 131, 132 and 90 (rule 9).

## TC-F0010-018 — Wrong commands
- **Then**: exit code 10 for an unknown action (rule 11), a missing `-t` or `-id`, an id
  that is not a number, and `item tag` without `-u` nor `-d` (rule 1). `-h` and `-v` exit
  with 0.

## TC-F0010-019 — Scalar properties are read as before
- **When**: `item create -p "(<text>:[draft] report)(<int>:25:int)"`.
- **Then**:
  1. The item holds the text `[draft] report` and the integer `25` (rule 8).
  2. No debug output is printed (rule 12).

# Test file
[`doka-api-tests/tests/F0010-cli-tags.rs`](../../doka-api-tests/tests/F0010-cli-tags.rs),
module `f0010_cli_tags_tests`. The `TEST_TO_RUN` list follows the F0003 convention, and
`TC-F0010-011 ↔ t10_…`, …, `-019 ↔ t90_…`.

The tests run the program found in `target/<profile>`. Build it first:

```bash
cargo build -p doka-cli
cargo test -p doka-api-tests --test F0010-cli-tags
```
