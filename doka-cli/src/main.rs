use std::collections::HashMap;
use std::env;
use std::path::Path;
use std::process::exit;

use anyhow::anyhow;

use common_config::conf_reader::{read_config, read_env};
use common_config::properties::{get_prop_value, set_prop_values};
use commons_error::*;

use crate::command_options::{Command, Params, display_commands, load_commands, parse_args};
use crate::customer_commands::{create_customer, delete_customer, disable_customer};
use crate::error_display::print_command_error;
use crate::file_commands::{file_download, file_info, file_list, file_loading, file_upload};
use crate::item_commands::{create_item, get_item, item_tag_delete, item_tag_update, search_item};
use crate::session_commands::session_login;
use crate::tag_commands::{create_tag, delete_tag, list_tags};
use crate::token_commands::token_generate;

mod command_options;
mod customer_commands;
mod error_display;
mod file_commands;
mod item_commands;
mod session_commands;
mod tag_commands;
mod token_commands;
mod value_list;

const PARAMETER_ERROR: u16 = 10;
const LOGIN_SESSION_FAILED: u16 = 30;
const DELETE_CUSTOMER_FAILED: u16 = 40;
const DISABLE_CUSTOMER_FAILED: u16 = 50;
const CREATE_CUSTOMER_FAILED: u16 = 60;
const GENERATE_TOKEN_FAILED: u16 = 80;
const CREATE_ITEM_FAILED: u16 = 90;
const GET_ITEM_FAILED: u16 = 100;
const PROP_ITEM_FAILED: u16 = 101;
const FILE_UPLOAD_FAILED: u16 = 110;
const FILE_DOWNLOAD_FAILED: u16 = 120;
const CREATE_TAG_FAILED: u16 = 130;
const LIST_TAG_FAILED: u16 = 131;
const DELETE_TAG_FAILED: u16 = 132;
const SUCCESS: u16 = 0;

const DOKA_CONFIG_FILE_NAME: &str = ".doka-config.json";

fn read_configuration_file() -> anyhow::Result<()> {
    // DOKA_CLI_ENV is interpreted as a directory containing the well-known
    // config file (DOKA_CONFIG_FILE_NAME). When unset, read_config falls back
    // to the user's home directory.
    let doka_env =
        read_env("DOKA_CLI_ENV").map(|dir| Path::new(&dir).join(DOKA_CONFIG_FILE_NAME).to_string_lossy().into_owned());
    let props = read_config("doka-cli", &doka_env, &Some("DOKA_CLUSTER_PROFILE".to_string()));

    set_prop_values(props);

    Ok(())
}

fn extract_mandatory_option(options: &HashMap<String, Option<String>>, key: &str) -> anyhow::Result<String> {
    let opt_value = options.get(key).ok_or_else(|| anyhow!("💣 Unknown parameter, option=[{}]", key))?;
    let value = opt_value.as_ref().ok_or_else(|| anyhow!("💣 Unknown parameter, option=[{}]", key))?;
    Ok(value.to_owned())
}

fn extract_option(options: &HashMap<String, Option<String>>, key: &str) -> anyhow::Result<Option<String>> {
    let opt_value = options.get(key);
    match opt_value {
        None => Ok(None),
        Some(o_value) => Ok(o_value.to_owned()),
    }
}

const BUILTIN_OBJECTS: &[&str] = &["help", "version", "token", "customer", "session", "tag", "item", "file"];

fn is_known_object(commands: &[Command], object: &str) -> bool {
    BUILTIN_OBJECTS.contains(&object) || commands.iter().any(|command| command.name == object)
}

fn is_known_action(commands: &[Command], object: &str, action: &str) -> bool {
    // "doka-cli -v" is not declared in commands.json
    (object, action) == ("version", "version")
        || commands.iter().any(|command| command.name == object && command.sub.iter().any(|sub| sub.name == action))
}

/// Read an option from its short flag, then from its long one
fn extract_long_option(options: &HashMap<String, Option<String>>, short: &str, long: &str) -> Option<String> {
    [short, long].iter().find_map(|key| options.get(*key).cloned().flatten())
}

fn dispatch(params: &Params, commands: &[Command]) -> u16 {
    match (params.object.as_str(), params.action.as_str()) {
        ("help", "help") => {
            display_commands(commands);
            SUCCESS
        }
        ("token", "generate") => {
            let Ok(cek_file) = extract_option(&params.options, "-c").map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let err = token_generate(cek_file.as_deref());
            success_or_err(err, GENERATE_TOKEN_FAILED)
        }
        ("customer", "create") => {
            let Ok((customer_name, email, admin_password)) = (|| -> anyhow::Result<(String, String, String)> {
                Ok((
                    extract_mandatory_option(&params.options, "-n")?,
                    extract_mandatory_option(&params.options, "-e")?,
                    extract_mandatory_option(&params.options, "-ap")?,
                ))
            })()
            .map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let err = create_customer(&customer_name, &email, &admin_password);
            success_or_err(err, CREATE_CUSTOMER_FAILED)
        }
        ("customer", "disable") => {
            let Ok(customer_code) = extract_mandatory_option(&params.options, "-cc").map_err(eprint_fwd!("Error"))
            else {
                return PARAMETER_ERROR;
            };
            let err = disable_customer(&customer_code);
            success_or_err(err, DISABLE_CUSTOMER_FAILED)
        }
        ("customer", "delete") => {
            let Ok(customer_code) = extract_mandatory_option(&params.options, "-cc").map_err(eprint_fwd!("Error"))
            else {
                return PARAMETER_ERROR;
            };
            let err = delete_customer(&customer_code);
            success_or_err(err, DELETE_CUSTOMER_FAILED)
        }
        ("session", "login") => {
            let Ok((user_name, user_password)) = (|| -> anyhow::Result<(String, String)> {
                Ok((extract_mandatory_option(&params.options, "-u")?, extract_mandatory_option(&params.options, "-p")?))
            })()
            .map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let err = session_login(&user_name, &user_password);
            success_or_err(err, LOGIN_SESSION_FAILED)
        }
        ("tag", "create") => {
            let mandatory = |short: &str, long: &str| match extract_long_option(&params.options, short, long) {
                Some(value) => Ok(value),
                None => extract_mandatory_option(&params.options, short),
            };
            let Ok((name, tag_type)) = (|| -> anyhow::Result<(String, String)> {
                Ok((mandatory("-n", "--name")?, mandatory("-t", "--type")?))
            })()
            .map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let o_values = extract_long_option(&params.options, "-v", "--values");
            let err = create_tag(&name, &tag_type, o_values.as_deref());
            success_or_err(err, CREATE_TAG_FAILED)
        }
        ("tag", "list") => success_or_err(list_tags(), LIST_TAG_FAILED),
        ("tag", "delete") => {
            let Ok(id) = extract_mandatory_option(&params.options, "-id").map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let Ok(tag_id) = id.parse::<i64>() else {
                print_command_error(&anyhow!("The id must be a number, id=[{}]", id));
                return PARAMETER_ERROR;
            };
            success_or_err(delete_tag(tag_id), DELETE_TAG_FAILED)
        }
        ("item", "create") => {
            let Ok((item_name, o_file_ref, o_path, o_properties)) =
                (|| -> anyhow::Result<(String, Option<String>, Option<String>, Option<String>)> {
                    Ok((
                        extract_mandatory_option(&params.options, "-n")?,
                        extract_option(&params.options, "-fr")?,
                        extract_option(&params.options, "-pt")?,
                        extract_option(&params.options, "-p")?,
                    ))
                })()
                .map_err(eprint_fwd!("Error"))
            else {
                return CREATE_ITEM_FAILED;
            };
            let err = create_item(&item_name, o_file_ref.as_deref(), o_path.as_deref(), o_properties.as_deref());
            success_or_err(err, CREATE_ITEM_FAILED)
        }
        ("item", "search") => {
            let o_filter = extract_option(&params.options, "-f")
                .ok()
                .flatten()
                .or_else(|| extract_option(&params.options, "--filter").ok().flatten());
            // search_item renders its own human-readable error (colored DFS
            // with a caret on the faulty zone) and returns an empty one, so that
            // success_or_err does not print a second, redundant line.
            let err = search_item(o_filter.as_deref());
            success_or_err(err, GET_ITEM_FAILED)
        }
        ("item", "get") => {
            let Ok(id) = extract_mandatory_option(&params.options, "-id").map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let err = get_item(&id);
            success_or_err(err, GET_ITEM_FAILED)
        }
        ("item", "tag") => {
            let Ok((id, o_delete_prop, o_add_props)) =
                (|| -> anyhow::Result<(String, Option<String>, Option<String>)> {
                    Ok((
                        extract_mandatory_option(&params.options, "-id")?,
                        extract_option(&params.options, "-d")?,
                        extract_option(&params.options, "-u")?,
                    ))
                })()
                .map_err(eprint_fwd!("Error"))
            else {
                return CREATE_ITEM_FAILED;
            };

            if o_add_props.is_none() && o_delete_prop.is_none() {
                print_command_error(&anyhow!("Unknown parameter, option=[-u] or [-d]"));
                return PARAMETER_ERROR;
            }

            let err = if o_add_props.is_some() {
                item_tag_update(&id, o_add_props.as_deref())
            } else {
                item_tag_delete(&id, o_delete_prop.as_deref())
            };
            success_or_err(err, PROP_ITEM_FAILED)
        }
        ("file", "upload") => {
            let Ok((item_info, path)) = (|| -> anyhow::Result<(String, String)> {
                Ok((
                    extract_mandatory_option(&params.options, "-ii")?,
                    extract_mandatory_option(&params.options, "-pt")?,
                ))
            })()
            .map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let err = file_upload(&item_info, &path);
            success_or_err(err, FILE_UPLOAD_FAILED)
        }
        ("file", "download") => {
            let Ok((path, file_ref)) = (|| -> anyhow::Result<(String, String)> {
                Ok((
                    extract_mandatory_option(&params.options, "-pt")?,
                    extract_mandatory_option(&params.options, "-fr")?,
                ))
            })()
            .map_err(eprint_fwd!("Error")) else {
                return PARAMETER_ERROR;
            };
            let err = file_download(&path, &file_ref);
            success_or_err(err, FILE_DOWNLOAD_FAILED)
        }
        ("file", "info") => {
            let Ok(file_ref) =
                (|| -> anyhow::Result<String> { Ok(extract_mandatory_option(&params.options, "-fr")?) })()
                    .map_err(eprint_fwd!("Error"))
            else {
                return PARAMETER_ERROR;
            };
            let err = file_info(&file_ref);
            success_or_err(err, FILE_DOWNLOAD_FAILED)
        }
        ("file", "list") => {
            let Ok(pattern) = (|| -> anyhow::Result<String> { Ok(extract_mandatory_option(&params.options, "-m")?) })()
                .map_err(eprint_fwd!("Error"))
            else {
                return PARAMETER_ERROR;
            };
            let err = file_list(&pattern);
            success_or_err(err, FILE_DOWNLOAD_FAILED)
        }
        ("file", "loading") => {
            let err = file_loading();
            success_or_err(err, FILE_DOWNLOAD_FAILED)
        }
        ("version", "version") => SUCCESS,
        (object, action) => {
            print_command_error(&anyhow!("Unknown action [{}] for [{}]", action, object));
            PARAMETER_ERROR
        }
    }
}

fn success_or_err(err: anyhow::Result<()>, err_code: u16) -> u16 {
    match err {
        Ok(_) => SUCCESS,
        Err(e) => {
            print_command_error(&e);
            err_code
        }
    }
}

///
/// dk [object] [action] [options]
///
/// We need a service discovery and/or a proxy to know where the services are located
/// They are potentially on different servers and ports
///
fn main() -> () {
    println!("doka-cli version {}", env!("CARGO_PKG_VERSION"));

    let args: Vec<String> = env::args().collect();
    let commands = load_commands();

    let params = match parse_args(&args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("💣 Error while parsing the arguments, err=[{}]", e);
            display_commands(&commands);
            exit_program(80);
        }
    };

    // dbg!(&params);

    if !is_known_object(&commands, &params.object) {
        eprintln!("💣 Unknown object [{}]", &params.object);
        eprintln!(
            "Expected one of: {}",
            commands.iter().map(|command| command.name.as_str()).collect::<Vec<_>>().join(", ")
        );
        display_commands(&commands);
        exit_program(PARAMETER_ERROR as i32);
    }

    if !is_known_action(&commands, &params.object, &params.action) {
        print_command_error(&anyhow!("Unknown action [{}] for [{}]", &params.action, &params.object));
        exit_program(PARAMETER_ERROR as i32);
    }

    match read_configuration_file() {
        Ok(_) => {}
        Err(e) => {
            eprintln!("💣 Error while reading the configuration file, err=[{}]", e);
            exit_program(110);
        }
    }

    let server_host = get_prop_value("server.host").unwrap();
    println!("Server host [{}]", &server_host);

    // main routing

    let exit_code = dispatch(&params, &commands);
    exit_program(exit_code as i32);
}

fn exit_program(code: i32) -> ! {
    println!("Terminated [{}]", code);
    exit(code)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use regex::Regex;

    use crate::command_options::load_commands;
    use crate::is_known_action;

    /// An action that is missing from commands.json is refused before dispatch
    #[test]
    fn ut_f0010_dispatch_and_commands_json_agree() {
        let re = Regex::new(r#"\("(\w+)", "(\w+)"\) =>"#).unwrap();
        let handled: BTreeSet<(String, String)> =
            re.captures_iter(include_str!("main.rs")).map(|c| (c[1].to_owned(), c[2].to_owned())).collect();
        let mut declared: BTreeSet<(String, String)> = load_commands()
            .iter()
            .flat_map(|command| command.sub.iter().map(|sub| (command.name.clone(), sub.name.clone())))
            .collect();
        declared.insert(("version".to_owned(), "version".to_owned()));
        assert_eq!(declared, handled);
    }

    #[test]
    fn ut_f0010_unknown_actions() {
        let commands = load_commands();
        assert!(is_known_action(&commands, "help", "help"));
        assert!(is_known_action(&commands, "version", "version"));
        assert!(is_known_action(&commands, "customer", "disable"));
        assert!(!is_known_action(&commands, "item", "blah"));
        assert!(!is_known_action(&commands, "tag", "blah"));
    }
}
