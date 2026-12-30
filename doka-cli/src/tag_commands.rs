use anyhow::anyhow;

use common_config::properties::get_prop_value;
use dkdto::web_types::{AddTagRequest, TagElement};
use doka_cli::request_client::DocumentServerClient;

use crate::session_commands::read_session_id;
use crate::value_list::{format_list, parse_list};

fn document_server_client() -> anyhow::Result<DocumentServerClient> {
    let server_host = get_prop_value("server.host")?;
    let document_server_port: u16 = get_prop_value("ds.port")?.parse()?;
    println!("Document server port : {}", document_server_port);
    Ok(DocumentServerClient::new(&server_host, document_server_port))
}

/// Create a tag. The values are the vocabulary of a `multi` tag, written as a list.
/// Only the syntax of the list is checked here, the server checks the rest.
pub(crate) fn create_tag(name: &str, tag_type: &str, o_values: Option<&str>) -> anyhow::Result<()> {
    println!("👶 Creating the tag...");

    let predef_values = o_values.map(parse_list).transpose()?;
    let client = document_server_client()?;
    let sid = read_session_id()?;

    let request =
        AddTagRequest { name: name.to_owned(), tag_type: tag_type.to_owned(), default_value: None, predef_values };
    match client.create_tag(&request, &sid) {
        Ok(reply) => {
            println!("😎 Tag successfully created, id : {}", reply.tag_id);
            Ok(())
        }
        Err(e) => Err(anyhow!("{}", e.message)),
    }
}

/// List the tags, one per line
pub(crate) fn list_tags() -> anyhow::Result<()> {
    println!("👶 Listing the tags...");

    let client = document_server_client()?;
    let sid = read_session_id()?;

    match client.get_all_tag(&sid) {
        Ok(reply) => {
            println!("😎 Tags successfully found, count : {}", reply.tags.len());
            for tag in &reply.tags {
                println!("{}", format_tag(tag));
            }
            Ok(())
        }
        Err(e) => Err(anyhow!("{}", e.message)),
    }
}

/// Delete a tag. The server refuses if an item still carries it.
pub(crate) fn delete_tag(tag_id: i64) -> anyhow::Result<()> {
    println!("👶 Deleting the tag...");

    let client = document_server_client()?;
    let sid = read_session_id()?;

    match client.delete_tag(tag_id, &sid) {
        Ok(_) => {
            println!("😎 Tag successfully deleted, id : {}", tag_id);
            Ok(())
        }
        Err(e) => Err(anyhow!("{}", e.message)),
    }
}

fn format_tag(tag: &TagElement) -> String {
    let line = format!("id:{}\tname:{}\ttype:{}", tag.tag_id, tag.name, tag.tag_type);
    match &tag.predef_values {
        Some(values) => format!("{}\tvalues:{}", line, format_list(values)),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(tag_type: &str, predef_values: Option<Vec<String>>) -> TagElement {
        TagElement { tag_id: 42, name: "color".to_owned(), tag_type: tag_type.to_owned(), default_value: None, predef_values }
    }

    #[test]
    fn ut_f0010_vocabulary_is_shown_for_a_multi_tag_only() {
        let multi = tag("multi", Some(vec!["BLUE".to_owned(), "50%".to_owned()]));
        assert_eq!("id:42\tname:color\ttype:multi\tvalues:[BLUE, \"50#%\"]", format_tag(&multi));
        assert_eq!("id:42\tname:color\ttype:int", format_tag(&tag("int", None)));
    }
}
