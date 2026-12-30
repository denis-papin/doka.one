mod test_lib;

const TEST_TO_RUN: &[&str] = &[
    "t10_f0010_delete_unused_multi_tag",
    "t20_f0010_delete_unused_scalar_tag",
    "t30_f0010_delete_unknown_id",
    "t40_f0010_delete_twice",
    "t50_f0010_delete_tag_in_use",
];

/// IT-F0010-API — see `_ai/F0010-cli-multi-value-tags/integration_test_tag_delete.md`
#[cfg(test)]
mod f0010_tag_delete_tests {
    use rand::Rng;

    use dkdto::api_error::ApiError;
    use dkdto::error_codes::{STILL_IN_USE, TAG_NOT_FOUND};
    use dkdto::web_types::{AddItemRequest, AddTagRequest, AddTagValue, EnumTagValue, SimpleMessage};
    use doka_cli::request_client::{AdminServerClient, DocumentServerClient};

    use crate::TEST_TO_RUN;
    use crate::test_lib::{Lookup, get_login_request};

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

    fn create_tag(
        document_server: &DocumentServerClient,
        session_id: &str,
        name: &str,
        tag_type: &str,
        vocabulary: Option<&[&str]>,
    ) -> Result<i64, ApiError<'static>> {
        let request = AddTagRequest {
            name: name.to_string(),
            tag_type: tag_type.to_string(),
            default_value: None,
            predef_values: vocabulary.map(|values| values.iter().map(|v| v.to_string()).collect()),
        };
        Ok(document_server.create_tag(&request, session_id)?.tag_id)
    }

    fn is_listed(
        document_server: &DocumentServerClient,
        session_id: &str,
        tag_id: i64,
    ) -> Result<bool, ApiError<'static>> {
        Ok(document_server.get_all_tag(session_id)?.tags.iter().any(|t| t.tag_id == tag_id))
    }

    fn assert_error(result: Result<SimpleMessage, ApiError<'static>>, expected: &ApiError<'static>, proves: &str) {
        match result {
            Ok(_) => panic!("expected the error [{}] — {}", expected.message, proves),
            Err(e) => {
                assert_eq!(expected.http_error_code, e.http_error_code, "message=[{}] — {}", e.message, proves);
                assert_eq!(expected.message, e.message, "{}", proves);
            }
        }
    }

    /// TC-F0010-001 — An unused MV tag is deleted.
    #[test]
    fn t10_f0010_delete_unused_multi_tag() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t10_f0010_delete_unused_multi_tag")?;

        let tag_id = create_tag(&document_server, &session_id, &generate_random_tag(), "multi", Some(&["RED"]))?;
        assert!(is_listed(&document_server, &session_id, tag_id)?, "the tag must exist before the deletion");

        document_server.delete_tag(tag_id, &session_id)?;
        assert!(!is_listed(&document_server, &session_id, tag_id)?, "proves an unused MV tag is deleted (rule 4)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-002 — An unused scalar tag is deleted, and its name can be used again.
    #[test]
    fn t20_f0010_delete_unused_scalar_tag() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t20_f0010_delete_unused_scalar_tag")?;

        let name = generate_random_tag();
        let tag_id = create_tag(&document_server, &session_id, &name, "int", None)?;
        document_server.delete_tag(tag_id, &session_id)?;
        assert!(!is_listed(&document_server, &session_id, tag_id)?, "proves a scalar tag is deleted too (rule 4)");

        let new_tag_id = create_tag(&document_server, &session_id, &name, "multi", Some(&["RED"]))?;
        assert_ne!(tag_id, new_tag_id, "proves the tag created again has a new id (rule 4)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-003 — An id that does not exist is refused.
    #[test]
    fn t30_f0010_delete_unknown_id() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t30_f0010_delete_unknown_id")?;

        assert_error(
            document_server.delete_tag(999_999_999, &session_id),
            &TAG_NOT_FOUND,
            "proves a wrong id is not reported as a success (rule 13)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0010-004 — Deleting the same tag twice: the second call is refused.
    #[test]
    fn t40_f0010_delete_twice() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t40_f0010_delete_twice")?;

        let tag_id = create_tag(&document_server, &session_id, &generate_random_tag(), "text", None)?;
        document_server.delete_tag(tag_id, &session_id)?;
        assert_error(
            document_server.delete_tag(tag_id, &session_id),
            &TAG_NOT_FOUND,
            "proves the server looks at what it really deleted (rule 13)",
        );

        lookup.close();
        Ok(())
    }

    /// TC-F0010-005 — A tag in use is refused, even with an empty set, until the item drops it.
    #[test]
    fn t50_f0010_delete_tag_in_use() -> Result<(), ApiError<'static>> {
        let (lookup, document_server, session_id) = login("t50_f0010_delete_tag_in_use")?;

        for values in [vec!["RED".to_string()], vec![]] {
            let name = generate_random_tag();
            let tag_id = create_tag(&document_server, &session_id, &name, "multi", Some(&["RED"]))?;
            let property = AddTagValue {
                tag_id: None,
                tag_name: Some(name.clone()),
                value: EnumTagValue::Multi(Some(values.clone())),
            };
            let request =
                AddItemRequest { name: "TC-F0010-005".to_string(), file_ref: None, properties: Some(vec![property]) };
            let item_id = document_server.create_item(&request, &session_id)?.item_id;

            assert_error(
                document_server.delete_tag(tag_id, &session_id),
                &STILL_IN_USE,
                "proves a tag carried by an item is protected (rule 4)",
            );
            assert!(is_listed(&document_server, &session_id, tag_id)?, "proves the tag is kept (rule 4)");
            let reply = document_server.get_item(item_id, &session_id)?;
            let properties = reply.items[0].properties.as_ref().expect("the item lost its properties");
            assert!(
                properties.iter().any(|p| p.tag_name == name
                    && matches!(&p.value, EnumTagValue::Multi(Some(stored)) if *stored == values)),
                "proves the item keeps its set (rule 4)"
            );

            document_server.delete_item_tag(item_id, &[name], &session_id)?;
            document_server.delete_tag(tag_id, &session_id)?;
            assert!(
                !is_listed(&document_server, &session_id, tag_id)?,
                "proves the removal frees the tag (rules 4 and 14)"
            );
        }

        lookup.close();
        Ok(())
    }
}
