mod test_lib;

const TEST_TO_RUN: &[&str] = &[
    "t10_f0010_create_and_list_tags",
    "t20_f0010_set_on_an_item",
    "t30_f0010_special_values_round_trip",
    "t40_f0010_delete_tags",
    "t50_f0010_syntax_errors",
    "t60_f0010_server_refusals",
    "t70_f0010_no_session",
    "t80_f0010_wrong_commands",
    "t90_f0010_scalar_properties",
];

/// IT-F0010-CLI — see `_ai/F0010-cli-multi-value-tags/integration_test_cli_tags.md`
#[cfg(test)]
mod f0010_cli_tags_tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    use rand::Rng;

    use dkdto::api_error::ApiError;
    use dkdto::web_types::EnumTagValue;
    use doka_cli::request_client::{AdminServerClient, DocumentServerClient};

    use crate::TEST_TO_RUN;
    use crate::test_lib::{Lookup, get_login_request};

    /// Random tag name (avoids collisions on the shared customer schema)
    fn generate_random_tag() -> String {
        let mut rng = rand::thread_rng();
        let random_string: String = (0..12).map(|_| rng.gen_range('a'..='z')).collect();
        format!("tag_{}", random_string)
    }

    /// What a command printed, and its exit code
    struct Outcome {
        code: i32,
        stdout: String,
        stderr: String,
    }

    impl Outcome {
        fn ok(self) -> Self {
            assert_eq!(0, self.code, "the command must succeed, stdout=[{}], stderr=[{}]", self.stdout, self.stderr);
            self
        }

        fn fails(&self, code: i32, message: &str, proves: &str) {
            assert_eq!(code, self.code, "stdout=[{}], stderr=[{}] — {}", self.stdout, self.stderr, proves);
            assert_eq!(1, self.stderr.matches(message).count(), "stderr=[{}] — {}", self.stderr, proves);
        }

        /// The id of "... successfully created, id : 42"
        fn id(&self) -> i64 {
            let id = self.stdout.split("created, id : ").nth(1).expect("no id in the output");
            id.split_whitespace().next().unwrap().parse().unwrap()
        }
    }

    /// The `doka-cli` program, with its own configuration and working folder
    struct Cli {
        folder: PathBuf,
    }

    impl Cli {
        fn new(test_name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("doka_cli_{}_{}", test_name, std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            let config = serde_json::json!({"clusters": [{"name": "it", "constants": {}, "services": [{
                "name": "doka-cli",
                "properties": {
                    "working.folder": folder.to_str().unwrap(), "server.host": "localhost",
                    "as.port": "30060", "ds.port": "30070", "fs.port": "30080"
                }
            }]}]});
            fs::write(folder.join(".doka-config.json"), config.to_string()).unwrap();
            Cli { folder }
        }

        fn run(&self, args: &[&str]) -> Outcome {
            // The program is in target/<profile>, above the tests: how deep they are depends on the version of cargo
            let name = format!("doka-cli{}", std::env::consts::EXE_SUFFIX);
            let test_program = std::env::current_exe().unwrap();
            let program = test_program
                .ancestors()
                .skip(1)
                .map(|folder| folder.join(&name))
                .find(|path| path.is_file())
                .unwrap_or_else(|| PathBuf::from(&name));
            let output = Command::new(&program)
                .args(args)
                .env("DOKA_CLI_ENV", &self.folder)
                .env("DOKA_CLUSTER_PROFILE", "it")
                .env("NO_COLOR", "1")
                .output()
                .unwrap_or_else(|e| panic!("Run `cargo build -p doka-cli` first, path=[{:?}], err=[{}]", program, e));
            Outcome {
                code: output.status.code().unwrap(),
                stdout: String::from_utf8(output.stdout).unwrap(),
                stderr: String::from_utf8(output.stderr).unwrap(),
            }
        }

        /// The line of a tag in `tag list`
        fn listed(&self, name: &str) -> Option<String> {
            let list = self.run(&["tag", "list"]).ok();
            list.stdout.lines().find(|line| line.contains(&format!("\tname:{}\t", name))).map(str::to_string)
        }
    }

    impl Drop for Cli {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    /// Open a session with the program itself, and another one to read the items through the API
    fn login(test_name: &str) -> Result<(Lookup<'static>, Cli, DocumentServerClient, String), ApiError<'static>> {
        let lookup = Lookup::new(test_name, TEST_TO_RUN);
        let request = get_login_request(&lookup.props());
        let cli = Cli::new(test_name);
        cli.run(&["session", "login", "-u", &request.login, "-p", &request.password]).ok();
        let session_id = AdminServerClient::new("localhost", 30060).login(&request)?.session_id;
        Ok((lookup, cli, DocumentServerClient::new("localhost", 30070), session_id))
    }

    /// The set of an item, None if the item does not carry the tag
    fn stored_set(
        document_server: &DocumentServerClient,
        session_id: &str,
        item_id: i64,
        tag_name: &str,
    ) -> Result<Option<Vec<String>>, ApiError<'static>> {
        let reply = document_server.get_item(item_id, session_id)?;
        let properties = reply.items[0].properties.as_deref().unwrap_or(&[]);
        Ok(properties.iter().find(|p| p.tag_name == tag_name).map(|p| match &p.value {
            EnumTagValue::Multi(Some(values)) => values.clone(),
            other => panic!("a set was expected, value=[{:?}]", other),
        }))
    }

    /// TC-F0010-011 — Create tags and list them.
    #[test]
    fn t10_f0010_create_and_list_tags() -> Result<(), ApiError<'static>> {
        let (lookup, cli, _, _) = login("t10_f0010_create_and_list_tags")?;
        let (color, size, prio) = (generate_random_tag(), generate_random_tag(), generate_random_tag());

        let id = cli.run(&["tag", "create", "-n", &color, "-t", "multi", "-v", "[RED, BLUE, GREEN]"]).ok().id();
        cli.run(&["tag", "create", "--name", &size, "--type", "MULTI", "--values", "[S]"]).ok();
        cli.run(&["tag", "create", "-n", &prio, "-t", "int"]).ok();

        let line = cli.listed(&color).expect("the tag is not listed");
        assert!(line.starts_with(&format!("id:{}\tname:{}\ttype:multi\tvalues:[", id, color)), "line=[{}]", line);
        for value in ["RED", "BLUE", "GREEN"] {
            assert!(line.contains(value), "proves the vocabulary is stored and shown (rules 2 and 3), line=[{}]", line);
        }
        let line = cli.listed(&size).expect("the tag is not listed");
        assert!(line.ends_with("type:multi\tvalues:[S]"), "proves the long options work (rule 1), line=[{}]", line);
        let line = cli.listed(&prio).expect("the tag is not listed");
        assert!(line.ends_with("\ttype:int"), "proves a scalar tag shows no vocabulary (rule 3), line=[{}]", line);

        lookup.close();
        Ok(())
    }

    /// TC-F0010-012 — Create an item with a set, find it, replace the set, empty it, remove the tag.
    #[test]
    fn t20_f0010_set_on_an_item() -> Result<(), ApiError<'static>> {
        let (lookup, cli, document_server, session_id) = login("t20_f0010_set_on_an_item")?;
        let color = generate_random_tag();
        cli.run(&["tag", "create", "-n", &color, "-t", "multi", "-v", "[BLUE, GREEN, RED]"]).ok();

        let property = format!("({}:[RED, BLUE, RED]:multi)", color);
        let item_id = cli.run(&["item", "create", "-n", "TC-F0010-012", "-p", &property]).ok().id();
        let set = || stored_set(&document_server, &session_id, item_id, &color);
        let mut values = set()?.expect("the item does not carry the tag");
        values.sort();
        assert_eq!(vec!["BLUE", "RED"], values, "proves a set is written on a new item (rule 7)");

        let found = cli.run(&["item", "search", "-f", &format!("({} ANY [RED])", color)]).ok();
        assert!(found.stdout.contains(&format!("id:{}\t", item_id)), "proves the item is found by its set");

        let id = item_id.to_string();
        cli.run(&["item", "tag", "-id", &id, "-u", &format!("({}:[GREEN]:MULTI)", color)]).ok();
        assert_eq!(Some(vec!["GREEN".to_string()]), set()?, "proves -u replaces the whole set (rule 7)");

        cli.run(&["item", "tag", "-id", &id, "-u", &format!("({}:[]:multi)", color)]).ok();
        assert_eq!(Some(vec![]), set()?, "proves an empty set keeps the tag on the item (rule 7)");

        cli.run(&["item", "tag", "-id", &id, "-d", &color]).ok();
        assert_eq!(None, set()?, "proves -d removes the tag from the item (rule 14)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-013 — Special characters survive, and the printed vocabulary can be used again.
    #[test]
    fn t30_f0010_special_values_round_trip() -> Result<(), ApiError<'static>> {
        let (lookup, cli, document_server, session_id) = login("t30_f0010_special_values_round_trip")?;
        let (label, copy) = (generate_random_tag(), generate_random_tag());
        let list = r##"["bleu foncé", "rouge, vif", "(brun)", "50#%", "a:b", "n##1", "dit #"or#""]"##;
        let mut expected = ["bleu foncé", "rouge, vif", "(brun)", "50%", "a:b", "n#1", "dit \"or\""];
        expected.sort();

        cli.run(&["tag", "create", "-n", &label, "-t", "multi", "-v", list]).ok();
        let line = cli.listed(&label).expect("the tag is not listed");
        let printed = line.split("\tvalues:").nth(1).expect("no vocabulary");

        // The printed list is given back to the program, for a tag and for an item
        cli.run(&["tag", "create", "-n", &copy, "-t", "multi", "-v", printed]).ok();
        let copied = cli.listed(&copy).expect("the tag is not listed");
        assert!(copied.ends_with(printed), "proves the printed vocabulary is a valid list (rule 5)");

        let property = format!("({}:{}:multi)", label, printed);
        let item_id = cli.run(&["item", "create", "-n", "TC-F0010-013", "-p", &property]).ok().id();
        let mut values = stored_set(&document_server, &session_id, item_id, &label)?.unwrap();
        values.sort();
        assert_eq!(expected.to_vec(), values, "proves no character is lost (rules 6 and 8)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-014 — Delete unused tags, a tag in use, and an id that does not exist.
    #[test]
    fn t40_f0010_delete_tags() -> Result<(), ApiError<'static>> {
        let (lookup, cli, _, _) = login("t40_f0010_delete_tags")?;
        let (size, prio, color) = (generate_random_tag(), generate_random_tag(), generate_random_tag());

        let size_id = cli.run(&["tag", "create", "-n", &size, "-t", "multi", "-v", "[S]"]).ok().id().to_string();
        let prio_id = cli.run(&["tag", "create", "-n", &prio, "-t", "int"]).ok().id().to_string();
        for (name, id) in [(&size, &size_id), (&prio, &prio_id)] {
            cli.run(&["tag", "delete", "-id", id]).ok();
            assert_eq!(None, cli.listed(name), "proves an unused tag is deleted (rule 4)");
        }

        let color_id = cli.run(&["tag", "create", "-n", &color, "-t", "multi", "-v", "[RED]"]).ok().id().to_string();
        let property = format!("({}:[RED]:multi)", color);
        let item_id = cli.run(&["item", "create", "-n", "TC-F0010-014", "-p", &property]).ok().id().to_string();
        let refused = cli.run(&["tag", "delete", "-id", &color_id]);
        refused.fails(132, "Trying to delete an item still in use", "proves a tag in use is protected (rule 4)");
        assert!(cli.listed(&color).is_some(), "proves the tag is kept (rule 4)");

        cli.run(&["item", "tag", "-id", &item_id, "-d", &color]).ok();
        cli.run(&["tag", "delete", "-id", &color_id]).ok();
        let again = cli.run(&["tag", "delete", "-id", &color_id]);
        again.fails(132, "Tag not found", "proves a wrong id is not a success (rule 13)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-015 — A syntax error is shown with a caret, and nothing is changed.
    #[test]
    fn t50_f0010_syntax_errors() -> Result<(), ApiError<'static>> {
        let (lookup, cli, document_server, session_id) = login("t50_f0010_syntax_errors")?;
        let color = generate_random_tag();

        let refused = cli.run(&["tag", "create", "-n", &color, "-t", "multi", "-v", "[BLUE, RED,]"]);
        refused.fails(130, "Invalid element in the list", "proves the message is shown once (rules 9 and 10)");
        let caret = "    [BLUE, RED,]\n               ^\n";
        assert!(refused.stderr.contains(caret), "proves the caret is under the error (rule 10): {}", refused.stderr);
        assert_eq!(None, cli.listed(&color), "proves nothing is created (rule 10)");

        cli.run(&["tag", "create", "-n", &color, "-t", "multi", "-v", "[RED]"]).ok();
        let good = format!("({}:[RED]:multi)", color);
        let bad = format!("({}:[\"(RED)]:multi)", color);
        let refused = cli.run(&["item", "create", "-n", "TC-F0010-015", "-p", &bad]);
        refused.fails(90, "Missing closing quote", "proves an open quote is not stored as a text (rule 8)");

        let item_id = cli.run(&["item", "create", "-n", "TC-F0010-015", "-p", &good]).ok().id();
        let refused = cli.run(&["item", "tag", "-id", &item_id.to_string(), "-u", &bad]);
        refused.fails(101, "Missing closing quote", "proves the update is refused too (rule 8)");
        let set = stored_set(&document_server, &session_id, item_id, &color)?;
        assert_eq!(Some(vec!["RED".to_string()]), set, "proves the item is unchanged (rule 10)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-016 — The message of the server is shown.
    #[test]
    fn t60_f0010_server_refusals() -> Result<(), ApiError<'static>> {
        let (lookup, cli, _, _) = login("t60_f0010_server_refusals")?;
        let (color, other) = (generate_random_tag(), generate_random_tag());
        cli.run(&["tag", "create", "-n", &color, "-t", "multi", "-v", "[RED]"]).ok();

        let property = format!("({}:[PINK]:multi)", color);
        let refused = cli.run(&["item", "create", "-n", "TC-F0010-016", "-p", &property]);
        refused.fails(90, "Bad tag definition", "proves a value outside the vocabulary says why (rule 9)");

        let vocabulary = "Incorrect predefined values for the tag";
        let without = cli.run(&["tag", "create", "-n", &other, "-t", "multi"]);
        without.fails(130, vocabulary, "proves the server checks a missing vocabulary (rule 2)");
        let duplicate = cli.run(&["tag", "create", "-n", &other, "-t", "multi", "-v", "[RED, RED]"]);
        duplicate.fails(130, vocabulary, "proves the server checks the duplicates (rule 2)");
        let scalar = cli.run(&["tag", "create", "-n", &other, "-t", "text", "-v", "[RED]"]);
        scalar.fails(130, vocabulary, "proves the server refuses a vocabulary on a scalar tag (rule 2)");
        let unknown = cli.run(&["tag", "create", "-n", &other, "-t", "colour"]);
        unknown.fails(130, "Incorrect tag type", "proves the server checks the type (rule 2)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-017 — Without a session, the command says so.
    #[test]
    fn t70_f0010_no_session() -> Result<(), ApiError<'static>> {
        let lookup = Lookup::new("t70_f0010_no_session", TEST_TO_RUN);
        let cli = Cli::new("t70_f0010_no_session");
        let message = "No open session. Run \"doka-cli session login\" first.";

        cli.run(&["tag", "list"]).fails(131, message, "proves the missing session is explained (rule 9)");
        cli.run(&["tag", "delete", "-id", "1"]).fails(132, message, "proves it for the deletion (rule 9)");
        cli.run(&["item", "create", "-n", "x"]).fails(90, message, "proves it for the old commands too (rule 9)");

        lookup.close();
        Ok(())
    }

    /// TC-F0010-018 — Wrong commands are refused, help and version still work.
    #[test]
    fn t80_f0010_wrong_commands() -> Result<(), ApiError<'static>> {
        let lookup = Lookup::new("t80_f0010_wrong_commands", TEST_TO_RUN);
        let cli = Cli::new("t80_f0010_wrong_commands");

        let proves = "proves an unknown action is refused (rule 11)";
        cli.run(&["item", "blah"]).fails(10, "Unknown action [blah] for [item]", proves);
        cli.run(&["tag", "blah"]).fails(10, "Unknown action [blah] for [tag]", proves);
        let proves = "proves a wrong option is refused (rule 1)";
        cli.run(&["tag", "create", "-n", "color"]).fails(10, "option=[-t]", proves);
        cli.run(&["tag", "delete"]).fails(10, "option=[-id]", proves);
        cli.run(&["tag", "delete", "-id", "color"]).fails(10, "The id must be a number, id=[color]", proves);
        cli.run(&["item", "tag", "-id", "1"]).fails(10, "option=[-u] or [-d]", proves);

        assert!(cli.run(&["-h"]).ok().stdout.contains("Delete a tag that no item uses"), "proves the help is complete");
        cli.run(&["-v"]).ok();

        lookup.close();
        Ok(())
    }

    /// TC-F0010-019 — Scalar properties are read as before, without debug output.
    #[test]
    fn t90_f0010_scalar_properties() -> Result<(), ApiError<'static>> {
        let (lookup, cli, document_server, session_id) = login("t90_f0010_scalar_properties")?;
        let (title, prio) = (generate_random_tag(), generate_random_tag());

        let properties = format!("({}:[draft] report)({}:25:int)", title, prio);
        let created = cli.run(&["item", "create", "-n", "TC-F0010-019", "-p", &properties]).ok();
        assert!(!created.stderr.contains(".rs:"), "proves the debug output is gone (rule 12): {}", created.stderr);

        let reply = document_server.get_item(created.id(), &session_id)?;
        let stored = reply.items[0].properties.as_ref().expect("the item has no property");
        let value = |name: &str| stored.iter().find(|p| p.tag_name == name).map(|p| p.value.to_string());
        assert_eq!(Some("[draft] report".to_string()), value(&title), "proves a text in brackets is a text (rule 8)");
        assert_eq!(Some("25".to_string()), value(&prio), "proves an integer is read as before (rule 8)");

        lookup.close();
        Ok(())
    }
}
