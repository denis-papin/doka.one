mod test_lib;

const TEST_TO_RUN: &[&str] = &[
    "t10_f0007_any_literals",
    "t20_f0007_all_literals",
    "t30_f0007_none_literals",
    "t40_f0007_is_exact_set",
    "t50_f0007_is_empty_set",
    "t60_f0007_any_wildcard",
    "t70_f0007_all_wildcard",
    "t80_f0007_none_wildcard",
    "t90_f0007_wildcard_positions",
    "t100_f0007_any_module",
    "t110_f0007_is_module",
    "t120_f0007_two_multi_tags",
    "t130_f0007_multi_and_scalar",
    "t140_f0007_write_and_read",
    "t150_f0007_is_ignores_the_order",
    "t160_f0007_any_empty_expansion",
    "t170_f0007_none_empty_expansion",
    "t180_f0007_any_full_vocabulary",
    "t190_f0007_empty_list_per_operator",
    "t210_f0007_write_unknown_value",
    "t220_f0007_is_refuses_a_wildcard",
    "t230_f0007_unknown_literal",
    "t240_f0007_scalar_operator_on_multi",
    "t250_f0007_set_operator_on_scalar",
    "t260_f0007_quotes_are_optional",
    "t270_f0007_quoted_space_and_accent",
    "t280_f0007_quoted_separators",
    "t290_f0007_quoted_apostrophe",
    "t300_f0007_escapes",
    "t310_f0007_quoted_wildcards",
    "t320_f0007_underscore",
    "t330_f0007_quoted_other_operators",
    "t340_f0007_spaces",
    "t350_f0007_malformed_lists",
    "t360_f0007_is_percent_literal_or_wildcard",
    "t370_f0007_replace_a_set",
    "t380_f0007_value_and_tag_of_different_kinds",
    "t390_f0007_unknown_tag_name",
    "t400_f0007_missing_set",
    "t410_f0007_special_characters_round_trip",
    "t420_f0007_letter_case",
];

/// IT-F0007 — see `_ai/F0007-tag-multi-value/integration_test_tag_multi_value.md`
#[cfg(test)]
mod f0007_tag_multi_value_tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::OnceLock;

    use rand::Rng;

    use dkdto::api_error::ApiError;
    use dkdto::error_codes::{BAD_TAG_FOR_ITEM, MISSING_TAG_FOR_ITEM};
    use dkdto::web_types::{
        AddItemReply, AddItemRequest, AddItemTagRequest, AddTagReply, AddTagRequest, AddTagValue, EnumTagValue,
        ItemElement,
    };
    use doka_cli::request_client::{AdminServerClient, DocumentServerClient};

    use crate::TEST_TO_RUN;
    use crate::test_lib::{Lookup, get_login_request};

    const V_COLOR: &[&str] = &["BLUE", "GOLD", "GREEN", "RED", "YELLOW"];
    const V_MODULE: &[&str] = &["BACKEND", "FRONTEND"];
    const V_LABEL: &[&str] = &[
        "bleu foncé",
        "Bleu foncé",
        "l'élite",
        "rouge, vif",
        "50%",
        "50 euros",
        "dit \"or\"",
        "n#1",
        "[vert]",
        "(brun)",
        "IN_PROGRESS",
        "INSTALLED",
    ];

    /// Items of the data set 4
    const LABELS: &[(char, &[&str])] = &[
        ('O', &["bleu foncé"]),
        ('T', &["(brun)", "l'élite"]),
        ('U', &["rouge, vif"]),
        ('V', &["50%", "dit \"or\""]),
        ('W', &["50 euros", "n#1"]),
        ('X', &["IN_PROGRESS", "[vert]"]),
        ('Y', &["Bleu foncé", "INSTALLED"]),
    ];

    // ------------------------------------------------------------------
    // Data sets — each one is created once and shared by all the tests.
    // Its own random tag names keep it isolated on the shared customer schema.
    // ------------------------------------------------------------------

    struct Dataset {
        /// Placeholder used in the filters, for example `<color>` → random name of the tag
        tags: BTreeMap<&'static str, String>,
        items: BTreeMap<char, i64>,
    }

    impl Dataset {
        /// Replace the placeholders by the names of the tags
        fn filter(&self, template: &str) -> String {
            self.tags.iter().fold(template.to_string(), |f, (placeholder, name)| f.replace(placeholder, name))
        }
    }

    fn dataset_1(document_server: &DocumentServerClient, session_id: &str) -> &'static Dataset {
        static DATASET: OnceLock<Dataset> = OnceLock::new();
        DATASET.get_or_init(|| {
            let items: &[(char, &[&str])] = &[
                ('A', &["BLUE", "RED"]),
                ('B', &["BLUE", "YELLOW"]),
                ('C', &[]),
                ('D', &["GREEN"]),
                ('E', &["BLUE", "GREEN", "RED"]),
                ('F', &["RED"]),
                ('G', &["GOLD"]),
                ('H', &["GREEN", "RED"]),
                ('I', &["GOLD", "RED"]),
            ];
            let mut data = seed_single_tag(document_server, session_id, "<color>", V_COLOR, items);
            // Z does not carry the tag at all
            let untagged = create_item(document_server, session_id, "Z", vec![]).expect("seed of the item Z");
            data.items.insert('Z', untagged.item_id);
            data
        })
    }

    fn dataset_2(document_server: &DocumentServerClient, session_id: &str) -> &'static Dataset {
        static DATASET: OnceLock<Dataset> = OnceLock::new();
        DATASET.get_or_init(|| {
            let (color, module, prio) = (generate_random_tag(), generate_random_tag(), generate_random_tag());
            create_multi_tag(document_server, session_id, &color, V_COLOR).expect("seed of the tag color");
            create_multi_tag(document_server, session_id, &module, V_MODULE).expect("seed of the tag module");
            create_scalar_tag(document_server, session_id, &prio, "int").expect("seed of the tag prio");

            let items: &[(char, &[&str], &[&str], i64)] = &[
                ('J', &["RED"], &["BACKEND"], 25),
                ('K', &["RED"], &["FRONTEND"], 10),
                ('L', &["BLUE"], &["BACKEND"], 25),
                ('M', &["GREEN", "RED"], &["BACKEND", "FRONTEND"], 30),
                ('N', &[], &["FRONTEND"], 15),
            ];
            let items = items
                .iter()
                .map(|(letter, colors, modules, priority)| {
                    let properties = vec![
                        multi_prop(&color, colors),
                        multi_prop(&module, modules),
                        AddTagValue {
                            tag_id: None,
                            tag_name: Some(prio.clone()),
                            value: EnumTagValue::Integer(Some(*priority)),
                        },
                    ];
                    let reply = create_item(document_server, session_id, &letter.to_string(), properties);
                    (*letter, reply.expect("seed of an item").item_id)
                })
                .collect();
            Dataset { tags: BTreeMap::from([("<color>", color), ("<module>", module), ("<prio>", prio)]), items }
        })
    }

    fn dataset_3(document_server: &DocumentServerClient, session_id: &str) -> &'static Dataset {
        static DATASET: OnceLock<Dataset> = OnceLock::new();
        DATASET.get_or_init(|| {
            // Written on purpose without order and with a duplicate
            let items: &[(char, &[&str])] =
                &[('P', &[]), ('Q', &["GREEN"]), ('R', &["RED", "BLUE", "RED"]), ('S', &["RED", "GREEN"])];
            seed_single_tag(document_server, session_id, "<color>", V_COLOR, items)
        })
    }

    fn dataset_4(document_server: &DocumentServerClient, session_id: &str) -> &'static Dataset {
        static DATASET: OnceLock<Dataset> = OnceLock::new();
        DATASET.get_or_init(|| seed_single_tag(document_server, session_id, "<label>", V_LABEL, LABELS))
    }

    /// Create one MV tag and the items that carry it
    fn seed_single_tag(
        document_server: &DocumentServerClient,
        session_id: &str,
        placeholder: &'static str,
        vocabulary: &[&str],
        items: &[(char, &[&str])],
    ) -> Dataset {
        let tag = generate_random_tag();
        create_multi_tag(document_server, session_id, &tag, vocabulary).expect("seed of the tag");
        let items = items
            .iter()
            .map(|(letter, values)| {
                let reply =
                    create_item(document_server, session_id, &letter.to_string(), vec![multi_prop(&tag, values)]);
                (*letter, reply.expect("seed of an item").item_id)
            })
            .collect();
        Dataset { tags: BTreeMap::from([(placeholder, tag)]), items }
    }

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    /// Random tag name (avoids collisions on the shared customer schema)
    fn generate_random_tag() -> String {
        let mut rng = rand::thread_rng();
        let random_string: String = (0..12).map(|_| rng.gen_range('a'..='z')).collect();
        format!("tag_{}", random_string)
    }

    /// Log in and build the document-server client
    fn login(test_name: &str) -> Result<(Lookup<'static>, DocumentServerClient, String), ApiError<'static>> {
        let lookup = Lookup::new(test_name, TEST_TO_RUN);
        let props = lookup.props();
        let admin_server = AdminServerClient::new("localhost", 30060);
        let login_reply = admin_server.login(&get_login_request(&props))?;
        let document_server = DocumentServerClient::new("localhost", 30070);
        Ok((lookup, document_server, login_reply.session_id))
    }

    fn create_multi_tag(
        document_server: &DocumentServerClient,
        session_id: &str,
        name: &str,
        vocabulary: &[&str],
    ) -> Result<AddTagReply, ApiError<'static>> {
        let request = AddTagRequest {
            name: name.to_string(),
            tag_type: "multi".to_string(),
            default_value: None,
            predef_values: Some(vocabulary.iter().map(|v| v.to_string()).collect()),
        };
        document_server.create_tag(&request, session_id)
    }

    fn create_scalar_tag(
        document_server: &DocumentServerClient,
        session_id: &str,
        name: &str,
        tag_type: &str,
    ) -> Result<AddTagReply, ApiError<'static>> {
        let request = AddTagRequest {
            name: name.to_string(),
            tag_type: tag_type.to_string(),
            default_value: None,
            predef_values: None,
        };
        document_server.create_tag(&request, session_id)
    }

    fn set_value(values: &[&str]) -> EnumTagValue {
        EnumTagValue::Multi(Some(values.iter().map(|v| v.to_string()).collect()))
    }

    fn multi_prop(tag_name: &str, values: &[&str]) -> AddTagValue {
        AddTagValue { tag_id: None, tag_name: Some(tag_name.to_string()), value: set_value(values) }
    }

    fn create_item(
        document_server: &DocumentServerClient,
        session_id: &str,
        item_name: &str,
        properties: Vec<AddTagValue>,
    ) -> Result<AddItemReply, ApiError<'static>> {
        let request = AddItemRequest { name: item_name.to_string(), file_ref: None, properties: Some(properties) };
        document_server.create_item(&request, session_id)
    }

    /// The set that an item holds for a tag. The item must carry the tag.
    fn set_of(item: &ItemElement, tag_name: &str) -> Vec<String> {
        let properties = item.properties.as_ref().expect("the item has no property");
        let property = properties.iter().find(|p| p.tag_name == tag_name).expect("the item does not carry the tag");
        match &property.value {
            EnumTagValue::Multi(Some(values)) => values.clone(),
            other => panic!("expected a set, got [{:?}]", other),
        }
    }

    fn read_set(
        document_server: &DocumentServerClient,
        session_id: &str,
        item_id: i64,
        tag_name: &str,
    ) -> Result<Vec<String>, ApiError<'static>> {
        let reply = document_server.get_item(item_id, session_id)?;
        Ok(set_of(reply.items.first().expect("the item is missing"), tag_name))
    }

    /// The search must return exactly the items whose letters are in `expected`
    fn assert_found(
        document_server: &DocumentServerClient,
        session_id: &str,
        data: &Dataset,
        filter: &str,
        expected: &str,
        proves: &str,
    ) -> Result<(), ApiError<'static>> {
        let reply = document_server.search_item(Some(&data.filter(filter)), session_id)?;
        let found: BTreeSet<char> = reply
            .items
            .iter()
            .map(|item| {
                let entry = data.items.iter().find(|(_, id)| **id == item.item_id);
                *entry.unwrap_or_else(|| panic!("unexpected item [{}], filter=[{}]", item.item_id, filter)).0
            })
            .collect();
        assert_eq!(expected.chars().collect::<BTreeSet<char>>(), found, "filter=[{}] — {}", filter, proves);
        assert_eq!(expected.chars().count(), reply.items.len(), "an item is returned twice, filter=[{}]", filter);
        Ok(())
    }

    /// The call must fail with a 400 whose message starts with `expected`
    fn assert_refused<T>(result: Result<T, ApiError<'static>>, expected: &str, proves: &str) {
        match result {
            Ok(_) => panic!("expected the error [{}] — {}", expected, proves),
            Err(e) => {
                assert_eq!(400, e.http_error_code, "message=[{}] — {}", e.message, proves);
                assert!(e.message.starts_with(expected), "expected=[{}], got=[{}] — {}", expected, e.message, proves);
            }
        }
    }

    /// TC-F0007-001 — `ANY` with literals: overlap.
    #[test]
    fn t10_f0007_any_literals() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t10_f0007_any_literals")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [GREEN, RED])",
            "ADEFHI",
            "proves ANY selects any overlap, and neither {} nor an untagged item (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-002 — `ALL` with literals: superset.
    #[test]
    fn t20_f0007_all_literals() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t20_f0007_all_literals")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ALL [GREEN, RED])",
            "EH",
            "proves ALL needs every requested value (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-003 — `NONE` with literals: the empty set is in, the untagged item is out.
    #[test]
    fn t30_f0007_none_literals() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t30_f0007_none_literals")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> NONE [GREEN, RED])",
            "BCG",
            "proves NONE selects the disjoint sets, C ({}) included and Z (untagged) excluded (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-004 — `IS` selects the equal set only.
    #[test]
    fn t40_f0007_is_exact_set() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t40_f0007_is_exact_set")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> IS [GREEN, RED])",
            "H",
            "proves IS refuses a superset (E) and a subset (D) (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-005 — `IS []` selects the items whose stored set is empty.
    #[test]
    fn t50_f0007_is_empty_set() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t50_f0007_is_empty_set")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> IS [])",
            "C",
            "proves IS [] matches the empty set, not an untagged item (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-006 — `ANY` with a wildcard element.
    #[test]
    fn t60_f0007_any_wildcard() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t60_f0007_any_wildcard")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [G%, RED])",
            "ADEFGHI",
            "proves G% is expanded to GOLD and GREEN, then joined with RED (rules 5 and 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-007 — `ALL` with a wildcard element.
    #[test]
    fn t70_f0007_all_wildcard() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t70_f0007_all_wildcard")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ALL [G%, RED])",
            "EHI",
            "proves any value that G% stands for is enough, I has GOLD (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-008 — `NONE` with a wildcard element.
    #[test]
    fn t80_f0007_none_wildcard() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t80_f0007_none_wildcard")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> NONE [G%])",
            "ABCF",
            "proves the negated overlap on the expanded set (rules 5 and 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-009 — `%` as a prefix or a suffix.
    #[test]
    fn t90_f0007_wildcard_positions() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t90_f0007_wildcard_positions")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [G%])",
            "DEGHI",
            "proves the pattern G% (rule 5)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [%N])",
            "DEH",
            "proves the pattern %N covers the whole vocabulary value (rule 5)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-010 — `ANY` on a second vocabulary.
    #[test]
    fn t100_f0007_any_module() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t100_f0007_any_module")?;

        let data = dataset_2(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<module> ANY [BACKEND])",
            "JLM",
            "proves each tag has its own vocabulary (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-011 — `IS` with two values on the module tag.
    #[test]
    fn t110_f0007_is_module() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t110_f0007_is_module")?;

        let data = dataset_2(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<module> IS [BACKEND, FRONTEND])",
            "M",
            "proves the equality of two-value sets (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-012 — Two MV tags combined under `AND`.
    #[test]
    fn t120_f0007_two_multi_tags() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t120_f0007_two_multi_tags")?;

        let data = dataset_2(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [RED]) AND (<module> ANY [BACKEND])",
            "JM",
            "proves each condition has its own join (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-013 — An MV tag combined with an `Int` tag.
    #[test]
    fn t130_f0007_multi_and_scalar() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t130_f0007_multi_and_scalar")?;

        let data = dataset_2(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [RED]) AND (<prio> >= 18)",
            "JM",
            "proves a set condition and a scalar one coexist (rules 6 and 8)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-014 — A set is read back sorted, without duplicates.
    #[test]
    fn t140_f0007_write_and_read() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t140_f0007_write_and_read")?;

        let data = dataset_3(&document_server, &session_id);
        for (letter, expected, proves) in [
            ('P', vec![], "proves the empty set is stored (rules 2 and 3)"),
            ('Q', vec!["GREEN"], "proves a single value is stored (rules 2 and 3)"),
            ('R', vec!["BLUE", "RED"], "proves the set is sorted and deduplicated (rule 3)"),
        ] {
            let stored = read_set(&document_server, &session_id, data.items[&letter], &data.tags["<color>"])?;
            assert_eq!(expected, stored, "{}", proves);
        }

        lookup.close();
        Ok(())
    }

    /// TC-F0007-015 — `IS` does not depend on the order of the list.
    #[test]
    fn t150_f0007_is_ignores_the_order() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t150_f0007_is_ignores_the_order")?;

        let data = dataset_3(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> IS [GREEN, RED])",
            "S",
            "proves IS on a set written as RED, GREEN (rules 3 and 6)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> IS [RED, GREEN])",
            "S",
            "proves the filter list is sorted too (rules 3 and 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-016 — `ANY [Z%]` finds nothing.
    #[test]
    fn t160_f0007_any_empty_expansion() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t160_f0007_any_empty_expansion")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [Z%])",
            "",
            "proves a pattern without match is a valid filter that finds nothing (rule 7)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-017 — `NONE [Z%]` finds every tagged item.
    #[test]
    fn t170_f0007_none_empty_expansion() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t170_f0007_none_empty_expansion")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> NONE [Z%])",
            "ABCDEFGHI",
            "proves every tagged item is found, but not Z (rule 7)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-018 — `ANY [%]` finds every non-empty set.
    #[test]
    fn t180_f0007_any_full_vocabulary() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t180_f0007_any_full_vocabulary")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [%])",
            "ABDEFGHI",
            "proves [%] is an ordinary overlap: it excludes {} (rule 7)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-019 — The literal empty list, for each operator.
    #[test]
    fn t190_f0007_empty_list_per_operator() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t190_f0007_empty_list_per_operator")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [])",
            "C",
            "proves ANY [] names the empty set (rule 7)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> NONE [])",
            "ABDEFGHI",
            "proves NONE [] is the complement of ANY [] (rule 7)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ALL [])",
            "ABCDEFGHI",
            "proves ALL [] is true for every tagged item (rule 7)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> IS [])",
            "C",
            "proves IS [] equals ANY [] (rule 7)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-021 — A value outside the vocabulary is refused.
    #[test]
    fn t210_f0007_write_unknown_value() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t210_f0007_write_unknown_value")?;

        let color = generate_random_tag();
        let color_id = create_multi_tag(&document_server, &session_id, &color, V_COLOR)?.tag_id;

        for (tag_id, tag_name) in [(None, Some(color.clone())), (Some(color_id), None)] {
            let property = AddTagValue { tag_id, tag_name, value: set_value(&["RED", "PURPLE"]) };
            assert_refused(
                create_item(&document_server, &session_id, "TC-F0007-021", vec![property]),
                BAD_TAG_FOR_ITEM.message.as_ref(),
                "proves every element is checked before the set is stored (rule 3)",
            );
        }

        lookup.close();
        Ok(())
    }

    /// TC-F0007-022 — `IS` with a wildcard is refused.
    #[test]
    fn t220_f0007_is_refuses_a_wildcard() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t220_f0007_is_refuses_a_wildcard")?;

        let data = dataset_1(&document_server, &session_id);
        assert_refused(
            document_server.search_item(Some(&data.filter("(<color> IS [G%])")), &session_id),
            "WildcardNotAllowed",
            "proves IS only compares exact sets (rule 5)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-023 — An unknown literal is refused.
    #[test]
    fn t230_f0007_unknown_literal() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t230_f0007_unknown_literal")?;

        let data = dataset_1(&document_server, &session_id);
        assert_refused(
            document_server.search_item(Some(&data.filter("(<color> ANY [PURPLE])")), &session_id),
            "UnknownPredefValue",
            "proves a literal must be in the vocabulary (rule 5)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-024 — A scalar operator on an MV tag is refused.
    #[test]
    fn t240_f0007_scalar_operator_on_multi() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t240_f0007_scalar_operator_on_multi")?;

        let data = dataset_1(&document_server, &session_id);
        assert_refused(
            document_server.search_item(Some(&data.filter(r#"(<color> == "RED")"#)), &session_id),
            "TagIncompatibleType",
            "proves an MV tag only accepts the set operators (rule 4)",
        );
        assert_refused(
            document_server.search_item(Some(&data.filter(r#"(<color> LIKE "R%")"#)), &session_id),
            "TagIncompatibleType",
            "proves LIKE is refused too (rule 4)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-025 — A set operator on a scalar tag is refused.
    #[test]
    fn t250_f0007_set_operator_on_scalar() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t250_f0007_set_operator_on_scalar")?;

        let text = generate_random_tag();
        create_scalar_tag(&document_server, &session_id, &text, "text")?;
        let day = generate_random_tag();
        create_scalar_tag(&document_server, &session_id, &day, "date")?;

        assert_refused(
            document_server.search_item(Some(&format!("({} ANY [RED])", text)), &session_id),
            "TagIncompatibleType",
            "proves the set operators are reserved to the MV tags (rule 4)",
        );
        assert_refused(
            document_server.search_item(Some(&format!("({} ANY [RED])", day)), &session_id),
            "IncompatibleValueShape",
            "proves the check on dates also stops a list (F0005)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-026 — A quoted element means the same as a bare one.
    #[test]
    fn t260_f0007_quotes_are_optional() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t260_f0007_quotes_are_optional")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<color> ANY ["GREEN", "RED"])"#,
            "ADEFHI",
            "proves quotes are optional (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<color> ANY [GREEN, "RED"])"#,
            "ADEFHI",
            "proves both forms mix in one list (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<color> ANY ["G%", RED])"#,
            "ADEFGHI",
            "proves % is a wildcard between quotes too (rule 4)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-027 — Quoted element with a space and an accent.
    #[test]
    fn t270_f0007_quoted_space_and_accent() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t270_f0007_quoted_space_and_accent")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["bleu foncé"])"#,
            "O",
            "proves a space and an accent survive, and letter case counts: Y is excluded (rules 4 to 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-028 — Separators are ordinary characters between quotes.
    #[test]
    fn t280_f0007_quoted_separators() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t280_f0007_quoted_separators")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["rouge, vif"])"#,
            "U",
            "proves a quoted comma does not split the element (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["[vert]"])"#,
            "X",
            "proves quoted brackets do not end the list (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["(brun)"])"#,
            "T",
            "proves quoted parentheses do not end the filter (rule 4)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-029 — Quoted element with a single quote.
    #[test]
    fn t290_f0007_quoted_apostrophe() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t290_f0007_quoted_apostrophe")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["l'élite"])"#,
            "T",
            "proves the single quote is doubled in the SQL (rule 6)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> IS ["l'élite", "(brun)"])"#,
            "T",
            "proves the same with IS (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-030 — The three `#` escapes in a quoted element.
    #[test]
    fn t300_f0007_escapes() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t300_f0007_escapes")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r##"(<label> ANY ["dit #"or#""])"##,
            "V",
            "proves the escaped double quote (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["n##1"])"#,
            "W",
            "proves the escaped hash (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["50#%"])"#,
            "V",
            "proves the escaped percent is a literal: W (50 euros) is excluded (rule 4)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-031 — Wildcard in a quoted element.
    #[test]
    fn t310_f0007_quoted_wildcards() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t310_f0007_quoted_wildcards")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["50%"])"#,
            "VW",
            "proves % is a wildcard between quotes (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["%foncé"])"#,
            "OY",
            "proves a pattern can hold an accent (rule 5)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-032 — `_` is an ordinary character.
    #[test]
    fn t320_f0007_underscore() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t320_f0007_underscore")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<label> ANY [IN_%])",
            "X",
            "proves _ only matches _: Y (INSTALLED) is excluded (rule 5)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ANY ["IN_%"])"#,
            "X",
            "proves the same between quotes (rule 5)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-033 — Quoted elements with `ALL`, `NONE` and `IS`.
    #[test]
    fn t330_f0007_quoted_other_operators() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t330_f0007_quoted_other_operators")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> ALL ["50%", "n##1"])"#,
            "W",
            "proves ALL with a pattern and a literal (rule 6)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> NONE ["%foncé", "l'élite"])"#,
            "UVWX",
            "proves NONE with a pattern and a literal (rule 6)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            r#"(<label> IS ["n##1", "50 euros"])"#,
            "W",
            "proves IS in another order (rule 6)",
        )?;

        lookup.close();
        Ok(())
    }

    /// TC-F0007-034 — Spaces around and inside an element.
    #[test]
    fn t340_f0007_spaces() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t340_f0007_spaces")?;

        let data = dataset_1(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [  GREEN ,RED  ])",
            "ADEFHI",
            "proves spaces around an element do not matter (rule 4)",
        )?;
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY[GREEN,RED])",
            "ADEFHI",
            "proves the space before the list is optional (rule 4)",
        )?;
        assert_refused(
            document_server.search_item(Some(&data.filter(r#"(<color> ANY [" RED "])"#)), &session_id),
            "UnknownPredefValue",
            "proves spaces between quotes are part of the value (rules 4 and 5)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-035 — A malformed list is refused with a clear message.
    #[test]
    fn t350_f0007_malformed_lists() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t350_f0007_malformed_lists")?;

        let data = dataset_1(&document_server, &session_id);
        for (filter, expected) in [
            ("(<color> ANY RED)", "A list of values in brackets was expected"),
            (r#"(<color> ANY "RED")"#, "A list of values in brackets was expected"),
            ("(<color> == [RED])", "A list is not allowed after this operator"),
            (r#"(<color> == ["RED"])"#, "A list is not allowed after this operator"),
            ("(<color> ANY [RED)", "Missing closing bracket"),
            ("(<color> ANY [RED,])", "Invalid element in the list"),
            ("(<color> ANY [,RED])", "Invalid element in the list"),
            ("(<color> ANY [RED,,BLUE])", "Invalid element in the list"),
            ("(<color> ANY [DARK BLUE])", "Invalid element in the list"),
            ("(<color> ANY [foncé])", "Invalid element in the list"),
            (r#"(<color> ANY ["RED])"#, "Missing closing quote"),
            (r#"(<color> ANY ["n#1"])"#, "Invalid escape sequence"),
        ] {
            assert_refused(
                document_server.search_item(Some(&data.filter(filter)), &session_id),
                expected,
                &format!("proves the list syntax is checked, filter=[{}] (rule 4)", filter),
            );
        }

        lookup.close();
        Ok(())
    }

    /// TC-F0007-036 — `IS` with a percent between quotes.
    #[test]
    fn t360_f0007_is_percent_literal_or_wildcard() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t360_f0007_is_percent_literal_or_wildcard")?;

        let data = dataset_4(&document_server, &session_id);
        assert_found(
            &document_server,
            &session_id,
            data,
            r##"(<label> IS ["50#%", "dit #"or#""])"##,
            "V",
            "proves IS accepts an escaped percent (rules 4 and 5)",
        )?;
        assert_refused(
            document_server.search_item(Some(&data.filter(r##"(<label> IS ["50%", "dit #"or#""])"##)), &session_id),
            "WildcardNotAllowed",
            "proves the check looks at the wildcard, not at the character (rule 5)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-037 — An update replaces the set of an item.
    #[test]
    fn t370_f0007_replace_a_set() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t370_f0007_replace_a_set")?;

        let color = generate_random_tag();
        create_multi_tag(&document_server, &session_id, &color, V_COLOR)?;
        let item_id =
            create_item(&document_server, &session_id, "TC-F0007-037", vec![multi_prop(&color, &["RED"])])?.item_id;

        let request = AddItemTagRequest { properties: vec![multi_prop(&color, &["YELLOW", "BLUE", "YELLOW"])] };
        document_server.update_item_tag(item_id, &request, &session_id)?;
        assert_eq!(
            vec!["BLUE", "YELLOW"],
            read_set(&document_server, &session_id, item_id, &color)?,
            "proves an update replaces the set and normalises it (rule 3)"
        );

        let request = AddItemTagRequest { properties: vec![multi_prop(&color, &[])] };
        document_server.update_item_tag(item_id, &request, &session_id)?;
        assert!(
            read_set(&document_server, &session_id, item_id, &color)?.is_empty(),
            "proves the empty set keeps the tag on the item (rule 3)"
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-038 — A set and a scalar cannot replace each other.
    #[test]
    fn t380_f0007_value_and_tag_of_different_kinds() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t380_f0007_value_and_tag_of_different_kinds")?;

        let text = generate_random_tag();
        let text_id = create_scalar_tag(&document_server, &session_id, &text, "text")?.tag_id;
        let color = generate_random_tag();
        let color_id = create_multi_tag(&document_server, &session_id, &color, V_COLOR)?.tag_id;

        let by_name = AddTagValue { tag_id: None, tag_name: Some(text), value: set_value(&["RED"]) };
        assert_refused(
            create_item(&document_server, &session_id, "TC-F0007-038", vec![by_name]),
            BAD_TAG_FOR_ITEM.message.as_ref(),
            "proves a set is refused on a scalar tag found by name (rule 3)",
        );

        let by_id = AddTagValue { tag_id: Some(text_id), tag_name: None, value: set_value(&["RED"]) };
        assert_refused(
            create_item(&document_server, &session_id, "TC-F0007-038", vec![by_id]),
            MISSING_TAG_FOR_ITEM.message.as_ref(),
            "proves a set is refused on a scalar tag found by id (rule 3)",
        );

        let scalar = EnumTagValue::Text(Some("RED".to_string()));
        let by_id = AddTagValue { tag_id: Some(color_id), tag_name: None, value: scalar };
        assert_refused(
            create_item(&document_server, &session_id, "TC-F0007-038", vec![by_id]),
            MISSING_TAG_FOR_ITEM.message.as_ref(),
            "proves a scalar is refused on an MV tag found by id (rule 3)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-039 — A set never creates its tag on the fly.
    #[test]
    fn t390_f0007_unknown_tag_name() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t390_f0007_unknown_tag_name")?;

        let ghost = generate_random_tag();
        assert_refused(
            create_item(&document_server, &session_id, "TC-F0007-039", vec![multi_prop(&ghost, &["RED"])]),
            BAD_TAG_FOR_ITEM.message.as_ref(),
            "proves a set on an unknown tag is refused (rule 3)",
        );
        let tags = document_server.get_all_tag(&session_id)?.tags;
        assert!(tags.iter().all(|t| t.name != ghost), "proves the MV tag was not created (rule 3)");

        lookup.close();
        Ok(())
    }

    /// TC-F0007-040 — `Multi(None)` is refused.
    #[test]
    fn t400_f0007_missing_set() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t400_f0007_missing_set")?;

        let color = generate_random_tag();
        create_multi_tag(&document_server, &session_id, &color, V_COLOR)?;
        let property = AddTagValue { tag_id: None, tag_name: Some(color), value: EnumTagValue::Multi(None) };
        assert_refused(
            create_item(&document_server, &session_id, "TC-F0007-040", vec![property]),
            BAD_TAG_FOR_ITEM.message.as_ref(),
            "proves the empty set must be written as [] (rule 3)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0007-041 — Special characters survive, in get_item and in a search reply.
    #[test]
    fn t410_f0007_special_characters_round_trip() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t410_f0007_special_characters_round_trip")?;

        let data = dataset_4(&document_server, &session_id);
        let label = &data.tags["<label>"];
        let reply = document_server.search_item(Some(&data.filter("(<label> ANY [%])")), &session_id)?;
        assert_eq!(LABELS.len(), reply.items.len(), "proves [%] finds every non-empty set (rule 7)");

        for (letter, values) in LABELS {
            let mut expected = values.to_vec();
            expected.sort();
            let item_id = data.items[letter];

            let stored = read_set(&document_server, &session_id, item_id, label)?;
            assert_eq!(
                expected, stored,
                "proves no value is split, altered or lost, item [{}] (rules 2 and 3)",
                letter
            );

            let item = reply.items.iter().find(|i| i.item_id == item_id).expect("item missing from the search reply");
            assert_eq!(expected, set_of(item, label), "proves a search reply carries the set, item [{}]", letter);
        }

        lookup.close();
        Ok(())
    }

    /// TC-F0007-042 — Letter case counts.
    #[test]
    fn t420_f0007_letter_case() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t420_f0007_letter_case")?;

        let data = dataset_1(&document_server, &session_id);
        assert_refused(
            document_server.search_item(Some(&data.filter("(<color> ANY [red])")), &session_id),
            "UnknownPredefValue",
            "proves a literal must match exactly (rule 5)",
        );
        assert_found(
            &document_server,
            &session_id,
            data,
            "(<color> ANY [g%])",
            "",
            "proves a pattern follows the same rule, without an error (rules 5 and 7)",
        )?;

        lookup.close();
        Ok(())
    }
}
