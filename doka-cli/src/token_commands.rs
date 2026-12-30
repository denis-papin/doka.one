use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::ops::Add;
use std::path::{Path, PathBuf};

use anyhow::anyhow;
use chrono::{DateTime, Duration, Utc};
use common_config::conf_reader::{read_secret_file, secret_value};
use common_config::properties::get_prop_value;
use serde::{Deserialize, Serialize};

use dkcrypto::dk_crypto::CypherMode::CC20;
use dkcrypto::dk_crypto::DkEncrypt;

/// {"expiry_date":"2022-11-05T14:55:60Z"}
#[derive(Debug, Serialize, Deserialize)]
struct ClearSecurityToken {
    pub expiry_date: DateTime<Utc>,
}

impl ClearSecurityToken {
    pub fn new() -> Self {
        ClearSecurityToken { expiry_date: Utc::now().add(Duration::minutes(60)) }
    }
}

/// Name of the secret that holds the key
const CEK_SECRET_NAME: &str = "DOKA_CEK";

/// The key of the given file, or else the secret DOKA_CEK
fn read_cek(o_cek_file: Option<&str>) -> anyhow::Result<String> {
    match o_cek_file {
        Some(cek_file) => read_secret_file(Path::new(cek_file)),
        None => secret_value(CEK_SECRET_NAME)
            .ok_or_else(|| anyhow!("No key: use the option -c, or define the secret {}", CEK_SECRET_NAME)),
    }
}

///
pub fn token_generate(o_cek_file: Option<&str>) -> anyhow::Result<()> {
    println!("👶 Generate a security token...");

    let cek = read_cek(o_cek_file)?;
    let clear_token = serde_json::to_string(&ClearSecurityToken::new())?;
    let security_token = DkEncrypt::new(CC20).encrypt_str(&clear_token, &cek)?;

    write_security_token(&security_token)?;

    println!("Text Security token: {}", &clear_token);
    println!("😎 Security token generated successfully, token : {}... ", &security_token[0..7]);
    Ok(())
}

fn write_security_token(security_token: &str) -> anyhow::Result<()> {
    let mut file = File::create(get_target_file("token.id")?)?;
    // Write a byte string.
    file.write_all(&security_token.to_string().into_bytes()[..])?;
    println!("💾 Security token stored");
    Ok(())
}

pub fn read_security_token() -> anyhow::Result<String> {
    let file = File::open(get_target_file("token.id")?)?;
    let mut buf_reader = BufReader::new(file);
    let mut content: String = "".to_string();
    let _ = buf_reader.read_to_string(&mut content)?;
    Ok(content)
}

/// Get the location of a file into the working folder
pub fn get_target_file(termnination_path: &str) -> anyhow::Result<PathBuf> {
    let working_folder = get_prop_value("working.folder")?;

    // dbg!(&working_folder);
    Ok(Path::new(&working_folder).join(termnination_path))
}
