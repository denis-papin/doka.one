-- ============================================================================
-- F0007 — Multi tag type: SQL syntax validation harness
--
-- Purpose: prove the FINAL SQL (columns, predicates, GIN index, and the full
-- LEFT-OUTER-JOIN-per-condition query shape) is valid PostgreSQL and returns
-- the right rows — BEFORE writing any of the Rust DFS compilation chain.
--
-- This is a throwaway sandbox: it creates schema `f0007_validate`, seeds a few
-- items, runs one COMPLETE query per operator, and drops everything at the end.
-- Nothing here touches the real `cs_<customer>` schemas.
--
-- Run:  psql -f validate_multi_sql.sql "postgresql://user:pwd@host:5432/db"
--
-- Each query is preceded by the DFS filter it stands for and the item ids it
-- must return. Eyeball the result against the "-- expect:" line.
-- ============================================================================

SET client_encoding = 'UTF8';
DROP SCHEMA IF EXISTS f0007_validate CASCADE;
CREATE SCHEMA f0007_validate;
SET search_path TO f0007_validate;

-- --- Minimal shape of the three tables the feature touches ------------------
-- Only the columns relevant to F0007 are modelled.

CREATE TABLE item (
    id bigint PRIMARY KEY
);

CREATE TABLE tag_definition (
    id            bigint PRIMARY KEY,
    "name"        varchar(25) NOT NULL,
    "type"        varchar(25) NOT NULL,
    predef_values text[]                 -- added by F0006
);

CREATE TABLE tag_value (
    id          bigint PRIMARY KEY,
    tag_id      bigint NOT NULL,
    item_id     bigint NOT NULL,
    value_multi text[]                   -- NEW in F0007 (NULL for scalar tags)
);

-- The GIN index that backs the `&&` / `@>` / `=` array predicates.
CREATE INDEX tag_value_multi_gin_idx ON tag_value USING gin (value_multi);

-- The unique-row invariant that F0007 keeps: one row per (tag, item).
CREATE UNIQUE INDEX tag_value_tag_item_udx ON tag_value USING btree (tag_id, item_id);

-- --- Seed data --------------------------------------------------------------
-- One Multi tag `color` with a 5-value vocabulary, and one Multi tag `label` whose
-- values must be quoted in a DFS list.

-- CLI (define the Multi tag + its vocabulary), indicative only: doka-cli has no
-- such command, and writing a set with doka-cli is out of the scope of F0007:
--   doka-cli tag create --name color --type multi \
--                       --predef "BLUE,GOLD,GREEN,RED,YELLOW"
INSERT INTO tag_definition (id, "name", "type", predef_values) VALUES
    (1, 'color', 'multi', ARRAY['BLUE','GOLD','GREEN','RED','YELLOW']),
    (2, 'label', 'multi', ARRAY['50 euros','50%','IN_PROGRESS','INSTALLED','dit "or"','l''élite','rouge, vif']);

-- Items and their color set. value_multi is stored ALREADY sorted + deduped,
-- exactly as the write path (Rule 3) will canonicalize it.
-- The CLI column shows the tag as typed on the write side, e.g.
--   doka-cli item tag -id 1 -u "(color:RED,BLUE:multi)"
INSERT INTO item (id) VALUES (1),(2),(3),(4),(5),(6),(7);

INSERT INTO tag_value (id, tag_id, item_id, value_multi) VALUES
    (101, 1, 1, ARRAY['BLUE','RED']),          -- i1  CLI (color:RED,BLUE:multi)   -> {BLUE,RED}
    (102, 1, 2, ARRAY['BLUE','YELLOW']),       -- i2  CLI (color:BLUE,YELLOW:multi)-> {BLUE,YELLOW}
    (103, 1, 3, ARRAY[]::text[]),              -- i3  CLI (color::multi)           -> {}  (empty set)
    (104, 1, 4, ARRAY['BLUE','GREEN','RED']),  -- i4  CLI (color:GREEN,RED,BLUE:multi) -> {BLUE,GREEN,RED}
    (105, 1, 5, ARRAY['GREEN','RED']),         -- i5  CLI (color:GREEN,RED:multi)  -> {GREEN,RED}
    (106, 1, 6, ARRAY['GOLD']);                -- i6  CLI (color:GOLD:multi)       -> {GOLD}
INSERT INTO tag_value (id, tag_id, item_id, value_multi) VALUES
    (201, 2, 1, ARRAY['l''élite']),
    (202, 2, 2, ARRAY['rouge, vif']),
    (203, 2, 3, ARRAY['50%','dit "or"']),
    (204, 2, 4, ARRAY['50 euros']),
    (205, 2, 5, ARRAY['IN_PROGRESS']),
    (206, 2, 6, ARRAY['INSTALLED']);
-- i7 has NO color row at all — models an item never given the tag (no CLI write).

-- ============================================================================
-- The generator's per-condition shape (from SEARCH_CONDITION_SQL.md):
--
--   SELECT i.id
--   FROM item i
--   LEFT OUTER JOIN (
--       SELECT tv.item_id, tv.value_multi AS value
--       FROM tag_definition td
--       JOIN tag_value tv ON tv.tag_id = td.id
--                        AND td."name" = 'color'
--                        AND <PREDICATE>
--   ) ot_color_0 ON ot_color_0.item_id = i.id
--   WHERE ot_color_0.value IS NOT NULL
--
-- Only <PREDICATE> changes per operator. Each block below is a COMPLETE query.
-- ============================================================================

\echo '--- ANY [GREEN, RED]  -> expect: 1, 4, 5 ---'
-- DFS filter : (color ANY [GREEN, RED])
-- CLI        : doka-cli item search -f "(color ANY [GREEN, RED])"
-- predicate  : value_multi && ARRAY['GREEN','RED']
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi && ARRAY['GREEN','RED']::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- ALL [GREEN, RED]  -> expect: 4, 5 ---'
-- DFS filter : (color ALL [GREEN, RED])
-- CLI        : doka-cli item search -f "(color ALL [GREEN, RED])"
-- predicate  : value_multi && ARRAY['GREEN'] AND value_multi && ARRAY['RED']
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi && ARRAY['GREEN']::text[]
                     AND tv.value_multi && ARRAY['RED']::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- NONE [GREEN, RED]  -> expect: 2, 3, 6 (tagged-only; i7 absent) ---'
-- DFS filter : (color NONE [GREEN, RED])
-- CLI        : doka-cli item search -f "(color NONE [GREEN, RED])"
-- predicate  : NOT (value_multi && ARRAY['GREEN','RED'])
-- NOTE: i7 has no color row, so the JOIN never sees it and it is NOT returned
-- by NONE (nor by any other Multi clause). This is the defined behaviour: an
-- untagged item (no tag row) is distinct from the tagged empty set i3 (`{}`),
-- which DOES match. See F0007 rule 7 and IT-F0007 TC-003.
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND NOT (tv.value_multi && ARRAY['GREEN','RED']::text[])
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- IS [GREEN, RED]  -> expect: 5 ---'
-- DFS filter : (color IS [GREEN, RED])
-- CLI        : doka-cli item search -f "(color IS [GREEN, RED])"
-- predicate  : value_multi = ARRAY['GREEN','RED']
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi = ARRAY['GREEN','RED']::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- IS []  -> expect: 3 (the tagged empty set {}; NOT the untagged i7) ---'
-- DFS filter : (color IS [])
-- CLI        : doka-cli item search -f "(color IS [])"
-- predicate  : value_multi = ARRAY[]::text[]
-- Careful: `value IS NOT NULL` still holds for an empty array, so i3 is kept.
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi = ARRAY[]::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- ANY [G%, RED]  (G% -> {GOLD,GREEN})  -> expect: 1, 4, 5, 6 ---'
-- DFS filter : (color ANY [G%, RED])           compiled set {GOLD,GREEN,RED}
-- CLI        : doka-cli item search -f "(color ANY [G%, RED])"
-- The wildcard is expanded at COMPILE time; the SQL only ever sees literals.
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi && ARRAY['GOLD','GREEN','RED']::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- ALL [G%, RED]  -> expect: 4, 5 ---'
-- DFS filter : (color ALL [G%, RED])
-- CLI        : doka-cli item search -f "(color ALL [G%, RED])"
-- predicate  : value_multi && ARRAY['GOLD','GREEN'] AND value_multi && ARRAY['RED']
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi && ARRAY['GOLD','GREEN']::text[]
                     AND tv.value_multi && ARRAY['RED']::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

-- ============================================================================
-- Compile-time wildcard expansion, checked in SQL
-- These SELECTs mirror what type_resolver does in Rust: LIKE a predef value.
-- Use them to confirm your Rust expansion agrees with Postgres LIKE. One difference
-- is intended: in the DFS, `_` is an ordinary character (F0007 rule 5).
-- ============================================================================

\echo '--- expand G%  -> expect: {GOLD, GREEN} ---'
-- Fires for any DFS element carrying a wildcard, e.g. the `G%` in
--   (color ANY [G%, RED])   /   (color ALL [G%, RED])   /   (color NONE [G%])
SELECT array_agg(v ORDER BY v) AS expansion
FROM tag_definition td, unnest(td.predef_values) AS v
WHERE td."name" = 'color' AND v LIKE 'G%';

\echo '--- expand Z%  -> expect: NULL / empty (no vocabulary value matches) ---'
-- DFS: (color ANY [Z%]) -> the expansion is empty. No clause is dropped: the
-- resolver still emits a concrete predicate over the empty array (see the
-- boundary-inputs block below), which PostgreSQL evaluates to false.
SELECT array_agg(v ORDER BY v) AS expansion
FROM tag_definition td, unnest(td.predef_values) AS v
WHERE td."name" = 'color' AND v LIKE 'Z%';

-- ============================================================================
-- Boundary inputs — [%] (full vocabulary) and [] (empty-set selector).
-- F0007 rule 7: every clause emits a concrete predicate, nothing is dropped.
-- These prove the two extremes behave differently from a wildcard that merely
-- expands to nothing (Z% above).
-- ============================================================================

\echo '--- ANY [%]  (full vocabulary)  -> expect: 1, 2, 4, 5, 6  (all non-empty; i3 {} excluded) ---'
-- DFS filter : (color ANY [%])   compiled set = full vocabulary V
-- CLI        : doka-cli item search -f "(color ANY [%])"
-- predicate  : value_multi && ARRAY[<all V>]  -> matches every non-empty set
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi && ARRAY['BLUE','GOLD','GREEN','RED','YELLOW']::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- ANY [Z%]  (wildcard matched nothing)  -> expect: (no rows) ---'
-- DFS filter : (color ANY [Z%])   compiled set = {} (from a pattern)
-- predicate  : value_multi && ARRAY[]::text[]  -> always false
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi && ARRAY[]::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- ANY []  (literal empty list = empty-set selector)  -> expect: 3 ---'
-- DFS filter : (color ANY [])   special case: names the empty set (= IS [])
-- CLI        : doka-cli item search -f "(color ANY [])"
-- predicate  : value_multi = ARRAY[]::text[]  -> only the empty-set item
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi = ARRAY[]::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- NONE []  (complement of ANY [])  -> expect: 1, 2, 4, 5, 6  (all non-empty) ---'
-- DFS filter : (color NONE [])   predicate: value_multi <> ARRAY[]::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND tv.value_multi <> ARRAY[]::text[]
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

-- ============================================================================
-- ALL [] and quoted elements. The SQL doubles every `'` (F0002 rule 1); the other
-- special characters need no escape inside a SQL string.
-- ============================================================================

\echo '--- ALL []  (vacuous)  -> expect: 1, 2, 3, 4, 5, 6  (every tagged item; i7 absent) ---'
-- DFS filter : (color ALL [])   predicate: TRUE
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'color'
                     AND TRUE
) ot_color_0 ON ot_color_0.item_id = i.id
WHERE ot_color_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- label ANY ["l''élite"]  -> expect: 1 ---'
-- DFS filter : (label ANY ["l'élite"])
-- predicate  : tv.value_multi && ARRAY['l''élite']::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'label'
                     AND tv.value_multi && ARRAY['l''élite']::text[]
) ot_label_0 ON ot_label_0.item_id = i.id
WHERE ot_label_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- label ANY ["rouge, vif"]  -> expect: 2 ---'
-- DFS filter : (label ANY ["rouge, vif"])
-- predicate  : tv.value_multi && ARRAY['rouge, vif']::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'label'
                     AND tv.value_multi && ARRAY['rouge, vif']::text[]
) ot_label_0 ON ot_label_0.item_id = i.id
WHERE ot_label_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- label ANY ["dit #"or#""]  -> expect: 3 ---'
-- DFS filter : (label ANY ["dit #"or#""])
-- predicate  : tv.value_multi && ARRAY['dit "or"']::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'label'
                     AND tv.value_multi && ARRAY['dit "or"']::text[]
) ot_label_0 ON ot_label_0.item_id = i.id
WHERE ot_label_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- label ANY ["50#%"]  (literal percent)  -> expect: 3 ---'
-- DFS filter : (label ANY ["50#%"])
-- predicate  : tv.value_multi && ARRAY['50%']::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'label'
                     AND tv.value_multi && ARRAY['50%']::text[]
) ot_label_0 ON ot_label_0.item_id = i.id
WHERE ot_label_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- label ANY ["50%"]  (wildcard)  -> expect: 3, 4 ---'
-- DFS filter : (label ANY ["50%"])   compiled set {50 euros,50%}
-- predicate  : tv.value_multi && ARRAY['50 euros','50%']::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'label'
                     AND tv.value_multi && ARRAY['50 euros','50%']::text[]
) ot_label_0 ON ot_label_0.item_id = i.id
WHERE ot_label_0.value IS NOT NULL
ORDER BY i.id;

\echo '--- label ANY [IN_%]  (`_` is not a wildcard)  -> expect: 5 ---'
-- DFS filter : (label ANY [IN_%])   compiled set {IN_PROGRESS}
-- predicate  : tv.value_multi && ARRAY['IN_PROGRESS']::text[]
SELECT i.id
FROM item i
LEFT OUTER JOIN (
    SELECT tv.item_id, tv.value_multi AS value
    FROM tag_definition td
    JOIN tag_value tv ON tv.tag_id = td.id
                     AND td."name" = 'label'
                     AND tv.value_multi && ARRAY['IN_PROGRESS']::text[]
) ot_label_0 ON ot_label_0.item_id = i.id
WHERE ot_label_0.value IS NOT NULL
ORDER BY i.id;

-- ============================================================================
-- Optional: confirm the GIN index is usable by the overlap predicate.
-- On this tiny table Postgres will still pick a seq scan; use a larger seed
-- or `SET enable_seqscan = off;` to force the index and eyeball the plan.
-- ============================================================================

\echo '--- EXPLAIN of the ANY overlap predicate (index-usability sanity) ---'
SET enable_seqscan = off;
EXPLAIN
SELECT tv.item_id
FROM tag_value tv
WHERE tv.value_multi && ARRAY['GREEN','RED']::text[];
SET enable_seqscan = on;

-- --- Teardown ---------------------------------------------------------------
DROP SCHEMA f0007_validate CASCADE;
