mod test_lib;

const TEST_TO_RUN: &[&str] = &[
    "t10_f0006_create_multi_tag",
    "t20_f0006_reject_missing_vocabulary",
    "t30_f0006_reject_empty_vocabulary",
    "t40_f0006_reject_duplicate_element",
    "t50_f0006_reject_blank_element",
    "t60_f0006_reject_vocabulary_on_scalar",
    "t70_f0006_unknown_type_unchanged",
    "t80_f0006_scalar_creation_unchanged",
    "t90_f0006_default_value_ignored",
    "t100_f0006_type_stored_lowercase",
    "t110_f0006_elements_trimmed",
    "t120_f0006_list_multi_and_scalar",
    "t130_f0006_vocabulary_special_characters",
    "t140_f0006_reject_scalar_value_on_multi",
];

/// IT-F0006 — see `_ai/F0006-mv-tag-creation/integration_test_mv_tag_creation.md`
#[cfg(test)]
mod f0006_mv_tag_creation_tests {
    use std::collections::BTreeSet;

    use rand::Rng;

    use dkdto::api_error::ApiError;
    use dkdto::error_codes::{BAD_TAG_DEFINITION, BAD_TAG_FOR_ITEM, INCORRECT_TAG_TYPE};
    use dkdto::web_types::{AddItemRequest, AddTagReply, AddTagRequest, AddTagValue, EnumTagValue, TagElement};
    use doka_cli::request_client::{AdminServerClient, DocumentServerClient};

    use crate::TEST_TO_RUN;
    use crate::test_lib::{Lookup, get_login_request};

    const SCALAR_TYPES: &[&str] = &["text", "bool", "int", "decimal", "date", "datetime", "link"];

    /// Random tag name (avoids collisions on the shared customer schema).
    /// Longer than in the other test files: one run of this file creates more than 30 tags.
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

    fn create_tag(
        document_server: &DocumentServerClient,
        session_id: &str,
        name: &str,
        tag_type: &str,
        predef_values: Option<&[&str]>,
    ) -> Result<AddTagReply, ApiError<'static>> {
        let request = AddTagRequest {
            name: name.to_string(),
            tag_type: tag_type.to_string(),
            default_value: None,
            predef_values: predef_values.map(|values| values.iter().map(|v| v.to_string()).collect()),
        };
        document_server.create_tag(&request, session_id)
    }

    /// All the listed tags with this name
    fn find_tags(
        document_server: &DocumentServerClient,
        session_id: &str,
        name: &str,
    ) -> Result<Vec<TagElement>, ApiError<'static>> {
        let reply = document_server.get_all_tag(session_id)?;
        Ok(reply.tags.into_iter().filter(|t| t.name == name).collect())
    }

    /// The tag with this name, which must be listed exactly once
    fn find_single_tag(
        document_server: &DocumentServerClient,
        session_id: &str,
        name: &str,
    ) -> Result<TagElement, ApiError<'static>> {
        let mut tags = find_tags(document_server, session_id, name)?;
        assert_eq!(1, tags.len(), "tag [{}] must be listed exactly once", name);
        Ok(tags.remove(0))
    }

    fn assert_error<T>(result: Result<T, ApiError<'static>>, expected: &ApiError<'static>, proves: &str) {
        match result {
            Ok(_) => panic!("expected the error [{}] — {}", expected, proves),
            Err(e) => {
                assert_eq!(400, e.http_error_code, "{}", proves);
                assert_eq!(expected.message, e.message, "{}", proves);
            }
        }
    }

    /// The vocabulary compared as a set, F0006 defines no order. A duplicate would still be seen.
    fn assert_vocabulary(tag: &TagElement, expected: &[&str], proves: &str) {
        let values = tag.predef_values.as_ref().unwrap_or_else(|| panic!("missing vocabulary — {}", proves));
        assert_eq!(expected.len(), values.len(), "{}", proves);
        let actual: BTreeSet<&str> = values.iter().map(|v| v.as_str()).collect();
        assert_eq!(expected.iter().copied().collect::<BTreeSet<&str>>(), actual, "{}", proves);
    }

    /// The creation is refused with the expected error and nothing is stored
    fn assert_rejected(
        document_server: &DocumentServerClient,
        session_id: &str,
        tag_type: &str,
        predef_values: Option<&[&str]>,
        expected: &ApiError<'static>,
        proves: &str,
    ) -> Result<(), ApiError<'static>> {
        let tag = generate_random_tag();
        assert_error(create_tag(document_server, session_id, &tag, tag_type, predef_values), expected, proves);
        assert!(
            find_tags(document_server, session_id, &tag)?.is_empty(),
            "a rejected tag must not be listed — proves nothing was stored ({})",
            proves
        );
        Ok(())
    }

    /// TC-F0006-001 — Create an MV tag with a valid vocabulary.
    #[test]
    fn t10_f0006_create_multi_tag() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t10_f0006_create_multi_tag")?;

        let color = generate_random_tag();
        let reply = create_tag(&document_server, &session_id, &color, "multi", Some(&["BLUE", "GREEN", "RED"]))?;
        assert!(reply.tag_id > 0, "proves \"multi\" is accepted with a valid vocabulary (rules 1 and 2)");

        lookup.close();
        Ok(())
    }

    /// TC-F0006-002 — An MV tag without a vocabulary is rejected.
    #[test]
    fn t20_f0006_reject_missing_vocabulary() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t20_f0006_reject_missing_vocabulary")?;

        let proves = "proves the vocabulary is mandatory (rule 2)";
        assert_rejected(&document_server, &session_id, "multi", None, &BAD_TAG_DEFINITION, proves)?;

        lookup.close();
        Ok(())
    }

    /// TC-F0006-003 — An MV tag with an empty vocabulary is rejected.
    #[test]
    fn t30_f0006_reject_empty_vocabulary() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t30_f0006_reject_empty_vocabulary")?;

        let proves = "proves an empty list is treated like a missing one (rule 2)";
        assert_rejected(&document_server, &session_id, "multi", Some(&[]), &BAD_TAG_DEFINITION, proves)?;

        lookup.close();
        Ok(())
    }

    /// TC-F0006-004 — An MV tag with a duplicate element is rejected, even if the duplicates are not adjacent.
    #[test]
    fn t40_f0006_reject_duplicate_element() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t40_f0006_reject_duplicate_element")?;

        let proves = "proves duplicates are rejected, not silently removed (rule 2)";
        let values = ["RED", "BLUE", "RED"];
        assert_rejected(&document_server, &session_id, "multi", Some(&values), &BAD_TAG_DEFINITION, proves)?;

        lookup.close();
        Ok(())
    }

    /// TC-F0006-005 — An MV tag with a blank element is rejected.
    #[test]
    fn t50_f0006_reject_blank_element() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t50_f0006_reject_blank_element")?;

        for values in [["RED", ""], ["RED", "   "]] {
            let proves = "proves an element is trimmed before its length is checked (rule 2)";
            assert_rejected(&document_server, &session_id, "multi", Some(&values), &BAD_TAG_DEFINITION, proves)?;
        }

        lookup.close();
        Ok(())
    }

    /// TC-F0006-006 — A vocabulary on a scalar tag is rejected, even an empty one.
    #[test]
    fn t60_f0006_reject_vocabulary_on_scalar() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t60_f0006_reject_vocabulary_on_scalar")?;

        for tag_type in SCALAR_TYPES {
            let proves = format!("proves a vocabulary is refused on the type {} (rule 3)", tag_type);
            assert_rejected(&document_server, &session_id, tag_type, Some(&["S", "M"]), &BAD_TAG_DEFINITION, &proves)?;
        }
        let proves = "proves even an empty vocabulary is refused on a scalar tag (rule 3)";
        assert_rejected(&document_server, &session_id, "text", Some(&[]), &BAD_TAG_DEFINITION, proves)?;

        lookup.close();
        Ok(())
    }

    /// TC-F0006-007 — An unknown type still returns INCORRECT_TAG_TYPE.
    #[test]
    fn t70_f0006_unknown_type_unchanged() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t70_f0006_unknown_type_unchanged")?;

        let proves = "proves the type is checked before the vocabulary (rule 5)";
        assert_rejected(&document_server, &session_id, "multivalue", Some(&["RED"]), &INCORRECT_TAG_TYPE, proves)?;

        lookup.close();
        Ok(())
    }

    /// TC-F0006-008 — The creation of the scalar tags is unchanged.
    #[test]
    fn t80_f0006_scalar_creation_unchanged() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t80_f0006_scalar_creation_unchanged")?;

        for tag_type in SCALAR_TYPES {
            let name = generate_random_tag();
            create_tag(&document_server, &session_id, &name, tag_type, None)?;
            let tag = find_single_tag(&document_server, &session_id, &name)?;
            assert_eq!(*tag_type, tag.tag_type, "proves the scalar types are unchanged (rule 5)");
            assert_eq!(None, tag.predef_values, "proves a scalar tag has no vocabulary (rule 4)");
        }

        lookup.close();
        Ok(())
    }

    /// TC-F0006-009 — The default value of an MV tag is ignored.
    #[test]
    fn t90_f0006_default_value_ignored() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t90_f0006_default_value_ignored")?;

        let color = generate_random_tag();
        let request = AddTagRequest {
            name: color.clone(),
            tag_type: "multi".to_string(),
            default_value: Some("PURPLE".to_string()),
            predef_values: Some(vec!["BLUE".to_string(), "RED".to_string()]),
        };
        document_server.create_tag(&request, &session_id)?;

        let tag = find_single_tag(&document_server, &session_id, &color)?;
        assert_eq!(None, tag.default_value, "proves the default value is not stored (rule 4)");

        lookup.close();
        Ok(())
    }

    /// TC-F0006-010 — The type is accepted in any letter case and stored in lowercase.
    #[test]
    fn t100_f0006_type_stored_lowercase() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t100_f0006_type_stored_lowercase")?;

        let color = generate_random_tag();
        create_tag(&document_server, &session_id, &color, "MULTI", Some(&["BLUE", "RED"]))?;
        let size = generate_random_tag();
        create_tag(&document_server, &session_id, &size, "Text", None)?;

        let proves = "proves the canonical keyword is stored (rule 6)";
        assert_eq!("multi", find_single_tag(&document_server, &session_id, &color)?.tag_type, "{}", proves);
        assert_eq!("text", find_single_tag(&document_server, &session_id, &size)?.tag_type, "{}", proves);

        lookup.close();
        Ok(())
    }

    /// TC-F0006-011 — The elements are trimmed and the duplicates are case-sensitive.
    #[test]
    fn t110_f0006_elements_trimmed() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t110_f0006_elements_trimmed")?;

        let trimmed = generate_random_tag();
        create_tag(&document_server, &session_id, &trimmed, "multi", Some(&[" RED ", "BLUE"]))?;
        let tag = find_single_tag(&document_server, &session_id, &trimmed)?;
        assert_vocabulary(&tag, &["BLUE", "RED"], "proves the trimmed element is stored (rule 4)");

        let proves = "proves duplicates are compared after trimming (rule 2)";
        let values = ["RED", " RED "];
        assert_rejected(&document_server, &session_id, "multi", Some(&values), &BAD_TAG_DEFINITION, proves)?;

        let two_cases = generate_random_tag();
        create_tag(&document_server, &session_id, &two_cases, "multi", Some(&["RED", "red"]))?;
        let tag = find_single_tag(&document_server, &session_id, &two_cases)?;
        assert_vocabulary(&tag, &["RED", "red"], "proves the comparison is case-sensitive (rule 2)");

        lookup.close();
        Ok(())
    }

    /// TC-F0006-012 — The MV and the scalar tags are listed together.
    #[test]
    fn t120_f0006_list_multi_and_scalar() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t120_f0006_list_multi_and_scalar")?;

        let color = generate_random_tag();
        let color_id =
            create_tag(&document_server, &session_id, &color, "multi", Some(&["BLUE", "GREEN", "RED"]))?.tag_id;
        let size = generate_random_tag();
        create_tag(&document_server, &session_id, &size, "text", None)?;

        let tag = find_single_tag(&document_server, &session_id, &color)?;
        assert_eq!(color_id, tag.tag_id);
        assert_eq!("multi", tag.tag_type, "proves the MV tags are not hidden (capability 2, rule 2)");
        assert_vocabulary(&tag, &["BLUE", "GREEN", "RED"], "proves the vocabulary is returned (capability 2, rule 1)");

        let tag = find_single_tag(&document_server, &session_id, &size)?;
        assert_eq!("text", tag.tag_type);
        assert_eq!(None, tag.predef_values, "proves a client can tell the two kinds of tag apart (capability 2)");

        lookup.close();
        Ok(())
    }

    /// TC-F0006-013 — A vocabulary with special characters survives the round-trip.
    #[test]
    fn t130_f0006_vocabulary_special_characters() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t130_f0006_vocabulary_special_characters")?;

        let values = ["bleu foncé", "l'élite", "rouge, vif", "{vert}", r#"dit "or""#, r"a\b", "NULL"];
        let label = generate_random_tag();
        create_tag(&document_server, &session_id, &label, "multi", Some(&values))?;

        let tag = find_single_tag(&document_server, &session_id, &label)?;
        assert_vocabulary(&tag, &values, "proves no element is split, merged, altered or lost (rule 4)");

        lookup.close();
        Ok(())
    }

    /// TC-F0006-014 — A scalar value cannot be written on an MV tag.
    #[test]
    fn t140_f0006_reject_scalar_value_on_multi() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t140_f0006_reject_scalar_value_on_multi")?;

        let color = generate_random_tag();
        create_tag(&document_server, &session_id, &color, "multi", Some(&["BLUE", "RED"]))?;

        // The value belongs to the vocabulary on purpose: only its type is wrong
        let request = AddItemRequest {
            name: "TC-F0006-014".to_string(),
            file_ref: None,
            properties: Some(vec![AddTagValue {
                tag_id: None,
                tag_name: Some(color),
                value: EnumTagValue::Text(Some("RED".to_string())),
            }]),
        };
        let proves = "proves a scalar cannot be stored on an MV tag found by name (S7)";
        assert_error(document_server.create_item(&request, &session_id), &BAD_TAG_FOR_ITEM, proves);

        lookup.close();
        Ok(())
    }
}
