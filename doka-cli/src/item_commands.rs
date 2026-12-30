use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::anyhow;
use base64::Engine;
use colored::Colorize;
use regex::Regex;

use common_config::properties::get_prop_value;
use commons_error::*;
use dkdto::web_types::{
    AddItemRequest, AddItemTagRequest, AddTagValue, EnumTagValue, GetItemReply, TAG_TYPE_MULTI,
};
use doka_cli::request_client::{DocumentServerClient, FileServerClient};

use crate::error_display::print_error_at;
use crate::item_commands::DisplayFormat::{INLINE, JSON};
use crate::session_commands::read_session_id;
use crate::value_list::{ListError, MISSING_QUOTE, parse_list};

enum DisplayFormat {
    #[allow(dead_code)]
    INLINE,
    JSON,
}

///
pub(crate) fn get_item(id: &str) -> anyhow::Result<()> {
    println!("👶 Getting the item...");

    let server_host = get_prop_value("server.host")?;
    let document_server_port: u16 = get_prop_value("ds.port")?.parse()?;
    println!("Document server port : {}", document_server_port);
    let client = DocumentServerClient::new(&server_host, document_server_port);

    let item_id: i64 = id.parse()?;
    let sid = read_session_id()?;
    match client.get_item(item_id, &sid) {
        Ok(reply) => {
            println!("😎 Item successfully found, count : {} ", reply.items.len());
            let _ = show_items(&reply, JSON);
            Ok(())
        }
        Err(e) => Err(anyhow!("{} - {}", e.http_error_code, e.message)),
    }
}

///
pub(crate) fn search_item(filter: Option<&str>) -> anyhow::Result<()> {
    println!("👶 Searching items...");

    let server_host = get_prop_value("server.host")?;
    let document_server_port: u16 = get_prop_value("ds.port")?.parse()?;
    println!("Document server port : {}", document_server_port);
    let client = DocumentServerClient::new(&server_host, document_server_port);
    let sid = read_session_id()?;
    let wr_reply = client.search_item(filter, &sid);

    match wr_reply {
        Ok(reply) => {
            println!("😎 Item successfully found, count : {} ", reply.items.len());
            let _r = show_items(&reply, INLINE); // TODO handle error and use eprint_fwd!
            Ok(())
        }
        Err(e) => {
            render_search_error(filter, &e);
            // The error has already been rendered to the user; return a silent
            // sentinel so the caller does not print a second technical line.
            Err(anyhow!(""))
        }
    }
}

/// Render a search-time error in a human-readable form. When the server
/// returns a filter-parsing error with a 1-indexed character position in
/// `context[0]`, the offending character of the filter (DFS) is highlighted
/// in red with a caret underneath. Otherwise the message is printed plain.
fn render_search_error(filter: Option<&str>, e: &dkdto::api_error::ApiError<'static>) {
    let position = e.context.first().and_then(|s| s.parse::<usize>().ok());

    if let (Some(filter), Some(pos_1based)) = (filter, position) {
        // Server positions are 1-indexed against the raw filter string
        print_error_at("Filter", filter, pos_1based.saturating_sub(1), &e.message);
        return;
    }

    eprintln!();
    eprintln!("  {}", e.message.as_ref().red());
    eprintln!();
}

//
fn show_items(items: &GetItemReply, display_format: DisplayFormat) -> anyhow::Result<()> {
    match &display_format {
        DisplayFormat::INLINE => {
            for item in &items.items {
                let prop_str = match &item.properties {
                    None => "".to_string(),
                    Some(p) => {
                        let mut p_str: String = "".to_string();
                        for prop in p {
                            p_str.push_str(&prop.tag_name);
                            p_str.push_str(":");
                            p_str.push_str(&prop.value.to_string());
                            p_str.push_str("\t");
                        }
                        p_str
                    }
                };
                let default_value = "none".to_string();
                let file_ref = item.file_ref.as_ref().unwrap_or(&default_value);
                println!("id:{}\tname:{}\tfile_ref:{}\t{}", item.item_id, item.name, file_ref, prop_str);
            }
        }
        DisplayFormat::JSON => {
            let s = serde_json::to_string_pretty(&items.items).unwrap();
            println!("{}", &s);
        }
    }
    Ok(())
}

fn extract_parts(input: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let re = Regex::new(r#"^([^:]+):(.+)?:([^:]+)?$"#).unwrap();
    if let Some(captures) = re.captures(input) {
        let part1 = match captures.get(1) {
            None => None,
            Some(v) => Some(v.as_str().to_owned()),
        };

        let part2 = match captures.get(2) {
            None => None,
            Some(v) => Some(v.as_str().trim_matches('\'').to_owned()),
        };

        let part3 = match captures.get(3) {
            None => None,
            Some(v) => Some(v.as_str().to_owned()),
        };
        Some((part1, part2, part3))
    } else {
        None
    }
}

fn parse_property(prop: &str) -> anyhow::Result<(String, Option<String>, Option<String>)> {
    let nb_sep = prop.chars().filter(|&c| c == ':').count();
    let (tag_name, opt_tag_value, opt_tag_type) = match nb_sep {
        0 => (prop.to_owned(), None, None),
        1 => {
            let separator = prop.find(":").unwrap_or(prop.len());
            let (name, value) = prop.split_at(separator);
            (name.to_owned(), Some(value.replace(":", "").trim_matches('\'').to_owned()), None)
        }
        _ => {
            let (opt_name, opt_value, opt_type) = extract_parts(prop).unwrap();
            (opt_name.unwrap(), opt_value, opt_type)
        }
    };

    // dbg!(&opt_tag_value);

    Ok((tag_name, opt_tag_value, opt_tag_type))
}

///
/// The input must be of "age:24:integer" "age:24"  or "flag1"
///
fn build_item_tag(param_value: &str) -> anyhow::Result<AddTagValue> {
    let (tag_name, tag_value, tag_type) = parse_property(&param_value).map_err(tr_fwd!())?;

    let enum_tag_value = match (tag_value, tag_type) {
        (None, None) => EnumTagValue::Boolean(Some(true)),
        (Some(v), None) => EnumTagValue::Text(Some(v)),
        (None, Some(_)) => {
            return Err(anyhow!("Missing value for property: {}", param_value));
        }
        (Some(v), Some(t)) if t.eq_ignore_ascii_case(TAG_TYPE_MULTI) => return multi_tag_value(&tag_name, &v),
        (Some(v), Some(t)) => {
            let r = EnumTagValue::from_string(&v, &t);
            match r {
                Ok(v) => v,
                Err(_e) => {
                    return Err(anyhow!("Unknown property type in {}. Expected: text, bool, int, decimal, date, datetime, link, multi", param_value));
                }
            }
        }
    };

    Ok(AddTagValue { tag_id: None, tag_name: Some(tag_name), value: enum_tag_value })
}

///
pub(crate) fn create_item(
    item_name: &str,
    o_file_ref: Option<&str>,
    o_path: Option<&str>,
    o_properties: Option<&str>,
) -> anyhow::Result<()> {
    println!("👶 Creating the item...");

    // Fill the properties vector from the "(tag[:value[:link|date|text|number]])()..."
    let properties = build_properties_from_string(o_properties)?;

    let sid = read_session_id()?;

    let server_host = get_prop_value("server.host")?;
    let document_server_port: u16 = get_prop_value("ds.port")?.parse()?;
    let file_server_port: u16 = get_prop_value("fs.port")?.parse()?;
    let file_server_client = FileServerClient::new(&server_host, file_server_port);

    let new_file_ref = match o_path {
        None => None,
        Some(path) => {
            println!("Uploading the file...");
            let file = File::open(Path::new(path))?;
            let mut buf_reader = BufReader::new(file);
            let mut binary: Vec<u8> = vec![];
            let _n = buf_reader.read_to_end(&mut binary)?;
            let encoded_item_info = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(item_name);
            let fs_reply = file_server_client.upload(&encoded_item_info, &binary, &sid);

            if let Err(e) = fs_reply {
                return Err(anyhow!("File upload failed, {}", e.message));
            }
            Some(fs_reply.unwrap().file_ref)
        }
    };

    // println!("Document server port : {}", document_server_port);
    let document_server_client = DocumentServerClient::new(&server_host, document_server_port);

    // dbg!(&properties);

    let file_ref = if let Some(ref new_file_ref) = new_file_ref {
        println!("New file reference: {}", new_file_ref);
        Some(new_file_ref.clone())
    } else {
        // Ensure the file_ref exists
        if let Some(fr) = o_file_ref {
            let wt_get_file_info = file_server_client.info(fr, &sid);
            match wt_get_file_info {
                Ok(reply) => {
                    println!("File reference found, {}", reply.file_ref);
                    Some(reply.file_ref)
                }
                Err(_e) => {
                    eprintln!("Error, cannot find the file reference, {}", fr);
                    None
                }
            }
        } else {
            eprintln!("No file to link");
            None
        }
    };

    let add_item_request = AddItemRequest { name: item_name.to_owned(), file_ref, properties: Some(properties) };

    // dbg!(&add_item_request);
    let wt_create_item_reply = document_server_client.create_item(&add_item_request, &sid);

    match wt_create_item_reply {
        Ok(reply) => {
            println!("😎 Item successfully created, id : {} ", reply.item_id);
            Ok(())
        }
        Err(e) => Err(anyhow!("{}", e.message)),
    }
}

pub fn item_tag_update(id: &str, o_add_props: Option<&str>) -> anyhow::Result<()> {
    println!("👶 Change the item tags...");

    let item_id: i64 = id.parse()?;

    // Fill the properties vector from the "(tag[:value[:link|date|text|number]])()..."
    let properties = build_properties_from_string(o_add_props)?;
    // dbg!(&properties);

    let sid = read_session_id()?;
    let server_host = get_prop_value("server.host")?;
    let document_server_port: u16 = get_prop_value("ds.port")?.parse()?;

    let document_server_client = DocumentServerClient::new(&server_host, document_server_port);
    let add_item_tag_request = AddItemTagRequest { /*item_id,*/ properties };
    let r_add_item_tag = document_server_client.update_item_tag(item_id, &add_item_tag_request, &sid);

    match r_add_item_tag {
        Ok(_reply) => {
            println!("😎 Tags successfully added, for item id : {} ", item_id);
            Ok(())
        }
        Err(e) => Err(anyhow!("{}", e.message)),
    }
}

pub fn item_tag_delete(id: &str, o_delete_props: Option<&str>) -> anyhow::Result<()> {
    println!("👶 Delete the item tags...");

    let item_id: i64 = id.parse()?;
    // dbg!(&o_delete_props);

    let tag_names: Vec<String> = o_delete_props.unwrap_or("").split(',').map(|tag| tag.trim().to_string()).collect();

    let sid = read_session_id()?;
    let server_host = get_prop_value("server.host")?;
    let document_server_port: u16 = get_prop_value("ds.port")?.parse()?;

    let document_server_client = DocumentServerClient::new(&server_host, document_server_port);
    // let add_item_tag_request = AddItemTagRequest { item_id, properties };
    let r_add_item_tag = document_server_client.delete_item_tag(item_id, &tag_names, &sid);

    match r_add_item_tag {
        Ok(_reply) => {
            println!("😎 Tags successfully deleted, for item id : {} ", item_id);
            Ok(())
        }
        Err(e) => Err(anyhow!("{}", e.message)),
    }
}

/// Read "(name:value:type)(name:value)...". What stands between the properties is ignored.
fn build_properties_from_string(o_props: Option<&str>) -> anyhow::Result<Vec<AddTagValue>> {
    let text = o_props.unwrap_or("");
    let re = Regex::new(r"^\((.*?)\)")?;
    let mut props: Vec<AddTagValue> = vec![];
    let mut pos = 0;

    while let Some(open) = text[pos..].find('(').map(|i| pos + i) {
        if let Some((tag, length)) = read_multi_property(&text[open..])? {
            props.push(tag);
            pos = open + length;
        } else if let Some(cap) = re.captures(&text[open..]) {
            props.push(build_item_tag(&cap[1])?);
            pos = open + cap[0].len();
        } else {
            pos = open + 1;
        }
    }
    Ok(props)
}

/// Read a property "(name:[...]:multi)" at the start of the text, and return its length in bytes.
/// Inside the quotes of the list, the brackets and the colons are ordinary characters.
/// Return None when the property is not a set.
fn read_multi_property(text: &str) -> anyhow::Result<Option<(AddTagValue, usize)>> {
    let Some((name, value)) = text[1..].split_once(':') else {
        return Ok(None);
    };
    if name.contains(['(', ')']) || !value.trim_start().starts_with('[') {
        return Ok(None);
    }

    // Find the ")" that ends the property
    let mut in_list = true;
    let mut opening_quote: Option<usize> = None;
    let mut end = None;
    let mut chars = value.char_indices();
    while let Some((i, c)) = chars.next() {
        match (opening_quote, c) {
            (Some(_), '#') => {
                chars.next();
            }
            (Some(_), '"') => opening_quote = None,
            (Some(_), _) => {}
            (None, '"') if in_list => opening_quote = Some(i),
            (None, ']') => in_list = false,
            (None, ')') => {
                end = Some(i);
                break;
            }
            _ => {}
        }
    }

    if let Some(i) = opening_quote {
        // Reading on would cut the property in the wrong place, and store it as a text
        let index = value[..i].chars().count();
        return Err(ListError { text: value.to_owned(), index, message: MISSING_QUOTE }.into());
    }

    let Some(end) = end else {
        return Ok(None);
    };
    match value[..end].rsplit_once(':') {
        Some((list, tag_type)) if tag_type.eq_ignore_ascii_case(TAG_TYPE_MULTI) => {
            let tag = multi_tag_value(name, list)?;
            let length = 1 + name.len() + 1 + end + 1; // with "(", ":" and ")"
            Ok(Some((tag, length)))
        }
        _ => Ok(None),
    }
}

fn multi_tag_value(tag_name: &str, list: &str) -> anyhow::Result<AddTagValue> {
    let values = parse_list(list)?;
    Ok(AddTagValue { tag_id: None, tag_name: Some(tag_name.to_owned()), value: EnumTagValue::Multi(Some(values)) })
}

#[cfg(test)]
mod tests {
    use std::{dbg, println};

    use dkdto::web_types::{AddTagValue, EnumTagValue};

    use crate::item_commands::{build_item_tag, build_properties_from_string, extract_parts, parse_property};
    use crate::value_list::ListError;

    /// Tag names and values, as text
    fn read(props: &str) -> Vec<String> {
        let show = |p: &AddTagValue| format!("{}={:?}", p.tag_name.as_deref().unwrap_or(""), p.value);
        build_properties_from_string(Some(props)).expect(props).iter().map(show).collect()
    }

    fn multi(name: &str, values: &[&str]) -> String {
        let values = values.iter().map(|v| v.to_string()).collect();
        format!("{}={:?}", name, EnumTagValue::Multi(Some(values)))
    }

    fn text(name: &str, value: &str) -> String {
        format!("{}={:?}", name, EnumTagValue::Text(Some(value.to_owned())))
    }

    fn list_error(props: &str) -> (usize, &'static str) {
        let error = build_properties_from_string(Some(props)).expect_err(props);
        let error = error.downcast_ref::<ListError>().expect(props);
        (error.index, error.message)
    }

    #[test]
    fn ut_f0010_read_sets() {
        assert_eq!(vec![multi("color", &["BLUE", "RED"])], read("(color:[BLUE, RED]:multi)"));
        assert_eq!(vec![multi("color", &["RED", "BLUE", "RED"])], read("(color:[RED,BLUE,RED]:MULTI)"));
        assert_eq!(vec![multi("color", &[])], read("(color:[]:multi)"));
        assert_eq!(vec![multi("label", &["(brun)", "a:b"])], read(r#"(label:["(brun)", "a:b"]:multi)"#));
        assert_eq!(vec![multi("label", &["a\")", "]:multi)"])], read(r##"(label:["a#")", "]:multi)"]:multi)"##));
        let prio = format!("prio={:?}", EnumTagValue::Integer(Some(25)));
        assert_eq!(vec![multi("color", &["RED"]), prio.clone()], read("(color:[RED]:multi)(prio:25:int)"));
        assert_eq!(vec![prio, multi("label", &["é)"])], read(r#"(prio:25:int) (label:["é)"]:multi)"#));
    }

    #[test]
    fn ut_f0010_scalar_values_are_read_as_before() {
        assert_eq!(vec![text("category", "astro")], read("(category:astro)"));
        assert_eq!(vec![text("color", "[RED]")], read("(color:[RED])"));
        assert_eq!(vec![text("title", "[draft] report")], read("(title:[draft] report)"));
        assert_eq!(vec![text("title", "[draft] 5\" pipe")], read(r#"(title:[draft] 5" pipe)"#));
        assert_eq!(
            vec![text("title", "[draft] report"), multi("color", &["RED"])],
            read("(title:[draft] report)(color:[RED]:multi)")
        );
        assert_eq!(vec![format!("flag={:?}", EnumTagValue::Boolean(Some(true)))], read("(flag)"));
        assert!(read("").is_empty());
    }

    #[test]
    fn ut_f0010_refuse_wrong_sets() {
        assert_eq!((0, "A list of values in brackets was expected"), list_error("(color:RED:multi)"));
        assert_eq!((1, "Missing closing quote"), list_error(r#"(label:["(brun)]:multi)"#));
        assert_eq!((1, "Missing closing quote"), list_error(r#"(label:["(brun"#));
        assert_eq!((6, "Invalid element in the list"), list_error("(color:[BLUE,]:multi)"));
        assert_eq!((5, "Missing closing bracket"), list_error("(color:[BLUE:multi)"));
        assert_eq!(
            (4, "Wildcard not allowed in a value. Write \"#%\" between quotes"),
            list_error(r#"(label:["50%", "(x)"]:multi)"#)
        );
    }

    #[test]
    fn test_two_more_colon_prop_parsing() {
        let prop = "my_prop1:'value:value2':text";
        let x = extract_parts(prop);

        dbg!(&x);
        println!("-------------");

        let prop = "my_prop1:value:value2:text";
        let x = extract_parts(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1::type";
        let x = extract_parts(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1::";
        let x = extract_parts(prop);
        dbg!(&x);
        println!("-------------");
        // let (name, value, prop_type) = extract_prop(prop);
        // dbg!(name, value, prop_type);
        assert_eq!(2 + 2, 4);
    }

    #[test]
    fn test_prop_parsing() {
        let prop = "my_prop1:'value:value2':text";
        let x = parse_property(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1:value:value2:text";
        let x = parse_property(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1::type";
        let x = parse_property(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1::";
        let x = parse_property(prop);
        dbg!(&x);
        println!("-------------");
    }

    #[test]
    fn test_build_tag_value() {
        let prop = "my_double:3.14159:decimal";
        let x = build_item_tag(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_int:456:int";
        let x = build_item_tag(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_bool";
        let x = build_item_tag(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_bool:false:bool";
        let x = build_item_tag(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1:'mon text complet d été':text";
        let x = build_item_tag(prop);
        dbg!(&x);
        println!("-------------");
        let prop = "my_prop1:'mon text : complet d' été':text";
        let x = build_item_tag(prop);
        dbg!(&x);
        println!("-------------");
    }
}
