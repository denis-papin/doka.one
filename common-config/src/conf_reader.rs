use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{read_to_string, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::{Mutex, OnceLock};

use anyhow::anyhow;
use regex::Regex;
use commons_error::*;
use serde_derive::Deserialize;

/// Prefix of an environment value that points to a secret file instead of
/// holding the secret itself, e.g. `DOKA_CEK=file:/run/secrets/DOKA_CEK`.
const SECRET_FILE_PREFIX: &str = "file:";

/// Environment values already resolved in this process, keyed by variable name.
/// Each variable is resolved once and each secret file read once.
static RESOLVED_ENV_VALUES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

/// Environment variable that gives the path of the secrets file (F0012 Rule 6).
const SECRETS_FILE_VAR: &str = "DOKA_SECRETS_FILE";

/// Secrets file used when `DOKA_SECRETS_FILE` is not set, in the home directory.
const DEFAULT_SECRETS_FILE_NAME: &str = ".doka-secrets";

/// Content of the secrets file, read once.
static SECRETS: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Read a secret file: its content without the trailing line breaks (`\n`, `\r`).
/// Nothing else is trimmed. An unreadable or empty file is an error. The content
/// is never logged.
pub fn read_secret_file(secret_file: &Path) -> anyhow::Result<String> {
    let content = read_to_string(secret_file)
        .map_err(err_fwd!("Cannot read the secret file, filename=[{}]", secret_file.display()))?;

    let secret = content.trim_end_matches(|c| c == '\n' || c == '\r');
    if secret.is_empty() {
        return Err(anyhow!("The secret file is empty, filename=[{}]", secret_file.display()));
    }

    Ok(secret.to_string())
}

/// Path of the secrets file, and whether it must exist: `DOKA_SECRETS_FILE` when
/// it is set, else the optional `~/.doka-secrets`.
fn secrets_file_path() -> (PathBuf, bool) {
    match env::var(SECRETS_FILE_VAR) {
        Ok(path) => (PathBuf::from(path), true),
        Err(_) => {
            (dirs::home_dir().expect("Failed to determine home directory").join(DEFAULT_SECRETS_FILE_NAME), false)
        }
    }
}

/// Parse the `NAME=VALUE` lines of a secrets file. Empty lines and lines starting
/// with `#` are ignored; the value is taken as it is. The errors give the line
/// number, never the content.
fn parse_secrets(content: &str) -> anyhow::Result<HashMap<String, String>> {
    let mut secrets = HashMap::new();
    for (index, line) in content.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = match line.split_once('=') {
            Some((name, value)) if !name.trim().is_empty() && !value.is_empty() => (name.trim(), value),
            _ => return Err(anyhow!("Line {} is not NAME=VALUE", index + 1)),
        };
        if secrets.insert(name.to_string(), value.to_string()).is_some() {
            return Err(anyhow!("Line {} gives the secret [{}] a second time", index + 1, name));
        }
    }
    Ok(secrets)
}

/// The secrets of the secrets file, read once per process.
/// Aborts the process when the file cannot be used.
fn file_secrets() -> &'static HashMap<String, String> {
    SECRETS.get_or_init(|| {
        let (path, is_required) = secrets_file_path();
        if !is_required && !path.exists() {
            return HashMap::new();
        }
        let secrets = read_to_string(&path).map_err(|e| anyhow!(e)).and_then(|content| parse_secrets(&content));
        secrets.unwrap_or_else(|e| {
            eprintln!("💣 Cannot read the secrets file [{}]: {}", path.display(), e);
            exit(50);
        })
    })
}

/// The value of the secret `name`: the environment variable, or else the entry of
/// the secrets file. `None` when it is in neither.
///
/// A value starting with `file:` is replaced by the content of that file (see
/// `read_secret_file`); when that file cannot be read, the process aborts with the
/// variable name and the path, never the content.
pub fn secret_value(name: &str) -> Option<String> {
    let cache = RESOLVED_ENV_VALUES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut resolved = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(value) = resolved.get(name) {
        return Some(value.clone());
    }

    let raw_value = env::var(name).ok().or_else(|| file_secrets().get(name).cloned())?;
    let value = match raw_value.strip_prefix(SECRET_FILE_PREFIX) {
        None => raw_value,
        Some(secret_path) => match read_secret_file(Path::new(secret_path)) {
            Ok(secret) => secret,
            Err(e) => {
                eprintln!("💣 Cannot read the secret file of [{}]: {} ({})", name, secret_path, e);
                exit(50);
            }
        },
    };

    resolved.insert(name.to_string(), value.clone());
    Some(value)
}

/// Read the cluster profile value from the environment variable
/// Used to read the DOKA_CLUSTER_PROFILE variable
pub fn read_cluster_profile_from_env(var_name: &str) -> Option<String> {
    match env::var(var_name) {
        Ok(env) => Some(env),
        Err(e) => {
            eprintln!("💣 Cannot find the {} system variable: {}", var_name, e);
            None
        }
    }
}

/// Read the doka env value
/// It's the path where we can find the properties for the service
pub fn read_env(var_name: &str) -> Option<String> {
    let mut doka_env: Option<String> = None;
    let args: Vec<String> = env::args().collect();
    let mut index = 1;

    // Parse command-line arguments to look for "--env"
    while index < args.len() {
        let v = &args[index];
        match v.as_str() {
            "--env" => {
                if let Some(k) = args.get(index + 1) {
                    doka_env = Some(k.clone());
                }
                index += 2; // Skip the value after "--env"
            }
            _ => {
                index += 1;
            }
        }
    }

    // If no "--env" argument is found, check the environment variable
    if doka_env.is_none() {
        doka_env = match env::var(var_name) {
            Ok(env) => Some(env),
            Err(e) => {
                eprintln!("💣 Cannot find the {} system variable: {}", var_name, e);
                None
            }
        };
    }

    doka_env
}

/// Read the cluster profile value from the command line
/// For example, "--cluster-profile dev_02"
pub fn read_cluster_profile(cluster_var_name: &Option<String>) -> Option<String> {
    let mut cluster_profile: Option<String> = None;
    let args: Vec<String> = env::args().collect();
    let mut index = 1;

    // Parse command-line arguments to look for "--cluster-profile"
    while index < args.len() {
        let v = &args[index];
        match v.as_str() {
            "--cluster-profile" => {
                if let Some(k) = args.get(index + 1) {
                    cluster_profile = Some(k.clone());
                }
                index += 2; // Skip the value after "--cluster-profile"
            }
            _ => {
                index += 1;
            }
        }
    }

    if cluster_profile.is_none() {
        cluster_profile = read_cluster_profile_from_env(cluster_var_name.as_ref().unwrap());
    }

    cluster_profile
}

/// Read the configuration file from the project code and the environment variable
///  * If the o_config_file is defined, we take the property file from it.
///  * If not, we read the .xxx-config.json file from the user's base folder (or the argument --config-file)
///       and where the services are defined
///
/// A service's whole property set comes from its inline `properties` map (merged
/// with the cluster-level common properties). There is no external property file.
pub fn read_config( project_code: &str, o_config_file: &Option<String>, cluster_var_name: &Option<String>,) -> HashMap<String, String> {
    let config_file = match o_config_file {
        None => dirs::home_dir().expect("Failed to determine home directory").join(".doka-config.json"),
        Some(config_file) => {
            println!("🔧 Using the config file from the environment variable : {}", config_file);
            Path::new(config_file).to_path_buf()
        }
    };

    let (constants, properties) = if config_file.exists() {
        let cluster_configs = match read_cluster_configs(&config_file) {
            Ok(props) => props,
            Err(_) => {
                eprintln!("💣 Failed to read config from path: {:?}", config_file);
                exit(70);
            }
        };

        let profile_name = read_cluster_profile(&cluster_var_name).unwrap_or_else(|| {
            eprintln!("💣 Cluster profile name not found");
            exit(60);
        });

        // Resolve the selected profile, applying single-hop inheritance when requested
        let cluster = resolve_cluster_config(&cluster_configs, &profile_name);

        let os = std::env::consts::OS;
        let o_system_constants = match os {
            "windows" => cluster.constants_windows.as_ref(),
            "linux" => cluster.constants_linux.as_ref(),
            _ => None,
        };

        let mut constants = cluster.constants.map.clone();

        // Complete the constants list with the constants for the OS
        if let Some(os_constants) = o_system_constants {
            for (k, v) in &os_constants.map {
                constants.insert(k.clone(), v.clone());
            }
        }
        let constants: HashMap<String, String> = constants
            .into_iter()
            .map(|(k, v)| (k, replace_value_with_env_vars(&v)))
            .collect();

        let service = cluster.services.iter().find(|s| s.name == project_code).unwrap_or_else(|| {
            eprintln!("Service with name '{}' not found", project_code);
            exit(20);
        });

        // Service properties override the common ones when keys overlap
        let common = cluster.properties.as_ref().map(|cp| cp.map.clone()).unwrap_or_default();
        let properties = merge_maps(&common, &service.properties.map);

        (Some(constants), Some(properties))
    } else {
        eprintln!("💣 Config file [{}] does not exist", config_file.to_str().unwrap());
        exit(120);
    };
    let Ok(props) = resolve_properties(&constants, &properties) else {
        exit(100);
    };
    props
}

/// Struct matching the JSON structure for cluster configurations

#[derive(Deserialize, Debug, Clone)]
pub struct ClusterConfigs {
    pub clusters: Vec<ClusterConfig>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ClusterConfig {
    pub description: Option<String>,
    pub name: String,
    /// Optional name of a parent profile to inherit from (single hop only).
    pub inherit: Option<String>,
    /// Defaults to empty so an inheriting profile may omit it and take the
    /// parent's constants unchanged.
    #[serde(default)]
    pub constants: Constants,
    pub constants_linux: Option<Constants>,
    pub constants_windows: Option<Constants>,
    pub properties: Option<FlatProps>,
    /// Defaults to empty so an inheriting profile may omit it and take the
    /// parent's services unchanged.
    #[serde(default)]
    pub services: Vec<Service>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Constants {
    #[serde(flatten)]
    pub map: HashMap<String, String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct FlatProps {
    #[serde(flatten)]
    pub map: HashMap<String, String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Service {
    pub description: Option<String>,
    pub name: String,
    pub properties: FlatProps,
}

/// Reads the cluster configuration from a JSON file
pub fn read_cluster_configs(file_path: &Path) -> anyhow::Result<ClusterConfigs> {
    println!("Reading the properties from the file: {}", file_path.to_str().unwrap_or("Not found"));

    // Open the file
    let mut file = File::open(file_path).map_err(|e| {
        eprintln!("💣 Cannot open the configuration file: {:?}", e);
        anyhow!("Cannot open the configuration file: {:?}", file_path)
    })?;

    // Read the file contents into a string
    let mut json_data = String::new();
    file.read_to_string(&mut json_data).map_err(|e| {
        eprintln!("💣 Cannot read the configuration file: {:?}", e);
        anyhow!("Cannot read the configuration file: {:?}", file_path)
    })?;

    // Parse the JSON string into a ClusterConfigs struct
    let configs: ClusterConfigs = serde_json::from_str(&json_data).map_err(|e| {
        eprintln!("💣 Failed to parse JSON file: {:?}", e);
        anyhow!("Failed to parse JSON file into ClusterConfigs: {:?}", file_path)
    })?;

    // Reject duplicate profile names before any profile is selected, so the
    // mistake is caught whichever profile is later requested.
    let mut seen_names: HashSet<&str> = HashSet::new();
    for cluster in &configs.clusters {
        if !seen_names.insert(cluster.name.as_str()) {
            eprintln!("💣 Duplicate profile name '{}' in the configuration file", cluster.name);
            exit(45);
        }
    }

    println!("Successfully read configuration");

    Ok(configs)
}

/// Resolve the selected profile into a fully-merged, owned `ClusterConfig`.
///
/// When the profile declares `inherit`, every constant, property and service of
/// the named parent is merged in, then the child's own entries override the
/// parent's **per key**. Services are **additive only**: a child may add services
/// but never redefine one the parent declares. Inheritance is a **single hop**:
/// the parent must not itself inherit.
///
/// Only the selected profile and its single parent are resolved; other profiles
/// are never touched. The process aborts with a clear message on a missing
/// profile, a missing or chained parent, or a service-name collision.
fn resolve_cluster_config(configs: &ClusterConfigs, profile_name: &str) -> ClusterConfig {
    let child = configs.clusters.iter().find(|c| c.name == profile_name).unwrap_or_else(|| {
        eprintln!("💣 Cluster with profile name '{}' not found", profile_name);
        exit(10);
    });

    // No inheritance: the profile is used verbatim.
    let parent_name = match &child.inherit {
        None => return child.clone(),
        Some(name) => name,
    };

    let parent = configs.clusters.iter().find(|c| c.name == *parent_name).unwrap_or_else(|| {
        eprintln!("💣 Profile '{}' inherits from '{}', which does not exist", child.name, parent_name);
        exit(30);
    });

    // Single hop only: the parent must be a base profile.
    if parent.inherit.is_some() {
        eprintln!(
            "💣 Profile '{}' inherits from '{}', which itself inherits — inheritance is single-hop only",
            child.name, parent.name
        );
        exit(35);
    }

    // Services are additive: start from the parent's, append the child's, and
    // reject any name that the parent already declares.
    let mut services = parent.services.clone();
    for child_service in &child.services {
        if parent.services.iter().any(|s| s.name == child_service.name) {
            eprintln!(
                "💣 Profile '{}' redefines service '{}' inherited from '{}' — services are additive only",
                child.name, child_service.name, parent.name
            );
            exit(40);
        }
        services.push(child_service.clone());
    }

    ClusterConfig {
        description: child.description.clone(),
        name: child.name.clone(),
        inherit: None,
        constants: Constants { map: merge_maps(&parent.constants.map, &child.constants.map) },
        constants_windows: merge_constants_opt(&parent.constants_windows, &child.constants_windows),
        constants_linux: merge_constants_opt(&parent.constants_linux, &child.constants_linux),
        properties: merge_props_opt(&parent.properties, &child.properties),
        services,
    }
}

/// Per-key merge of two flat maps: start from `parent`, then let `child` override
/// key by key. A key only the parent has survives; a key the child defines wins.
fn merge_maps(parent: &HashMap<String, String>, child: &HashMap<String, String>) -> HashMap<String, String> {
    let mut merged = parent.clone();
    for (k, v) in child {
        merged.insert(k.clone(), v.clone());
    }
    merged
}

/// Merge two optional constant groups per key. A group present on only one side
/// is taken as-is.
fn merge_constants_opt(parent: &Option<Constants>, child: &Option<Constants>) -> Option<Constants> {
    match (parent, child) {
        (None, None) => None,
        (Some(p), None) => Some(p.clone()),
        (None, Some(c)) => Some(c.clone()),
        (Some(p), Some(c)) => Some(Constants { map: merge_maps(&p.map, &c.map) }),
    }
}

/// Merge two optional property groups per key. A group present on only one side
/// is taken as-is.
fn merge_props_opt(parent: &Option<FlatProps>, child: &Option<FlatProps>) -> Option<FlatProps> {
    match (parent, child) {
        (None, None) => None,
        (Some(p), None) => Some(p.clone()),
        (None, Some(c)) => Some(c.clone()),
        (Some(p), Some(c)) => Some(FlatProps { map: merge_maps(&p.map, &c.map) }),
    }
}

/// Resolve a service's property map into final values.
///
/// The map starts from the service's inline `properties` (already merged with the
/// cluster-level common properties); each value then has its environment
/// placeholders (`[[VAR]]`) and constants (`${NAME}`) interpolated, env before
/// constants. No external file is ever read.
pub fn resolve_properties(constants: &Option<HashMap<String, String>>, properties: &Option<HashMap<String, String>>,
) -> anyhow::Result<HashMap<String, String>> {
    let props = properties.clone().unwrap_or_default();

    // Loop over all the properties and replace the env vars then the constants in each property
    let resolved_props: HashMap<String, String> = props
        .into_iter()
        .map(|(key, value)| {
            let value_with_env = replace_value_with_env_vars(&value);
            (key, replace_value_with_constants(&value_with_env, constants))
        })
        .collect();

    println!("Resolved properties: {:?}", resolved_props.keys());

    Ok(resolved_props)
}

/// Collect the values referenced by `[[VAR]]` placeholders.
/// A `file:` value is replaced by its secret file's content (see `secret_value`).
/// Returns `Err` with the list of variables found neither in the environment nor in
/// the secrets file, so the caller can fail fast.
fn resolve_env_values(value: &str) -> Result<HashMap<String, String>, Vec<String>> {
    let env_placeholder_re = Regex::new(r"\[\[([^\[\]]+)\]\]").expect("Invalid env placeholder regex");
    let env_keys: HashSet<String> = env_placeholder_re
        .captures_iter(value)
        .map(|caps| caps[1].to_string())
        .collect();

    let mut env_values = HashMap::new();
    let mut missing = Vec::new();
    for env_key in env_keys {
        match secret_value(&env_key) {
            Some(value) => {
                env_values.insert(env_key, value);
            }
            None => {
                missing.push(env_key);
            }
        }
    }

    if missing.is_empty() {
        Ok(env_values)
    } else {
        Err(missing)
    }
}

/// Replaces environment variable placeholders in the format [[ENV_VAR]].
/// Aborts the process with a clear message when a referenced variable is not set,
/// so a missing secret (e.g. `[[DOKA_DB_PASSWORD]]`) fails fast instead of being
/// handed on verbatim.
fn replace_value_with_env_vars(value: &str) -> String {
    match resolve_env_values(value) {
        Ok(env_values) => replace_value_from_map(value, &Some(env_values), "[[", "]]"),
        Err(missing) => {
            let (path, _) = secrets_file_path();
            eprintln!("💣 Missing secret(s) {:?}: neither in the environment nor in [{}]", missing, path.display());
            exit(50);
        }
    }
}

/// Replaces a single property's value by substituting constants.
fn replace_value_with_constants(value: &str, constants: &Option<HashMap<String, String>>) -> String {
    replace_value_from_map(value, constants, "${", "}")
}

/// Replaces placeholders using a map and delimiters.
/// Example delimiters: ("${", "}") or ("[[", "]]").
fn replace_value_from_map(
    value: &str,
    values: &Option<HashMap<String, String>>,
    open: &str,
    close: &str,
) -> String {
    let mut resolved_value = String::with_capacity(value.len());
    resolved_value.push_str(value);

    if let Some(values_map) = values {
        for (key, replacement) in values_map {
            let placeholder = format!("{}{}{}", open, key, close);
            if resolved_value.contains(&placeholder) {
                resolved_value = resolved_value.replace(&placeholder, replacement);
            }
        }
    }

    resolved_value
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: build a flat string map from pairs.
    fn flat(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn should_report_missing_env_var() {
        // A missing [[VAR]] is surfaced as an error (the caller then aborts).
        let result = resolve_env_values("db=[[THIS_ENV_DOES_NOT_EXIST_12345]]");
        assert!(result.is_err());
        let missing = result.unwrap_err();
        assert!(missing.contains(&"THIS_ENV_DOES_NOT_EXIST_12345".to_string()));
    }

    #[test]
    fn should_resolve_present_env_var() {
        let env_var_name = if env::var("USERPROFILE").is_ok() {
            "USERPROFILE"
        } else if env::var("HOME").is_ok() {
            "HOME"
        } else {
            "PATH"
        };
        let value = format!("root=[[{}]]", env_var_name);
        let resolved = resolve_env_values(&value).expect("a present env var must resolve");
        assert!(resolved.contains_key(env_var_name));
    }

    #[test]
    fn should_replace_env_before_constants() {
        let env_var_name = if env::var("USERPROFILE").is_ok() {
            "USERPROFILE"
        } else if env::var("HOME").is_ok() {
            "HOME"
        } else {
            "PATH"
        };

        let mut constants = HashMap::new();
        constants.insert("ROOT".to_string(), "[[".to_string() + env_var_name + "]]");
        constants.insert("SUFFIX".to_string(), "config".to_string());
        let constants: HashMap<String, String> = constants
            .into_iter()
            .map(|(k, v)| (k, replace_value_with_env_vars(&v)))
            .collect();

        let with_env = replace_value_with_env_vars("${ROOT}/${SUFFIX}");
        let resolved = replace_value_with_constants(&with_env, &Some(constants));

        assert!(!resolved.contains("[["));
        assert!(!resolved.contains("${"));
    }

    #[test]
    fn merge_maps_child_wins_and_parent_only_keys_survive() {
        let parent = flat(&[("DB_HOST", "parent-host"), ("DB_USER", "parent-user")]);
        let child = flat(&[("DB_USER", "child-user")]);
        let merged = merge_maps(&parent, &child);
        assert_eq!(merged.get("DB_HOST").unwrap(), "parent-host"); // parent-only survives
        assert_eq!(merged.get("DB_USER").unwrap(), "child-user"); // child wins
    }

    #[test]
    fn resolve_cluster_config_merges_parent_into_child() {
        let parent = ClusterConfig {
            description: None,
            name: "parent".to_string(),
            inherit: None,
            constants: Constants { map: flat(&[("DB_HOST", "h"), ("DB_USER", "parent")]) },
            constants_windows: None,
            constants_linux: None,
            properties: Some(FlatProps { map: flat(&[("common.key", "from-parent")]) }),
            services: vec![Service {
                description: None,
                name: "key-manager".to_string(),
                properties: FlatProps { map: flat(&[("server.port", "20010")]) },
            }],
        };
        let child = ClusterConfig {
            description: None,
            name: "child".to_string(),
            inherit: Some("parent".to_string()),
            constants: Constants { map: flat(&[("DB_USER", "child")]) },
            constants_windows: None,
            constants_linux: None,
            properties: None,
            services: vec![Service {
                description: None,
                name: "doka-report".to_string(),
                properties: FlatProps { map: flat(&[("server.port", "20050")]) },
            }],
        };
        let configs = ClusterConfigs { clusters: vec![parent, child] };

        let resolved = resolve_cluster_config(&configs, "child");

        // Constants: parent-only key survives, overridden key takes the child's value.
        assert_eq!(resolved.constants.map.get("DB_HOST").unwrap(), "h");
        assert_eq!(resolved.constants.map.get("DB_USER").unwrap(), "child");
        // Common properties come from the parent.
        assert_eq!(resolved.properties.unwrap().map.get("common.key").unwrap(), "from-parent");
        // Services are additive: the parent's plus the child's.
        let service_names: Vec<&str> = resolved.services.iter().map(|s| s.name.as_str()).collect();
        assert!(service_names.contains(&"key-manager"));
        assert!(service_names.contains(&"doka-report"));
    }

    #[test]
    fn resolve_cluster_config_without_inherit_is_verbatim() {
        let base = ClusterConfig {
            description: None,
            name: "base".to_string(),
            inherit: None,
            constants: Constants { map: flat(&[("DB_USER", "denis")]) },
            constants_windows: None,
            constants_linux: None,
            properties: None,
            services: vec![Service {
                description: None,
                name: "key-manager".to_string(),
                properties: FlatProps { map: flat(&[("server.port", "20010")]) },
            }],
        };
        let configs = ClusterConfigs { clusters: vec![base] };

        let resolved = resolve_cluster_config(&configs, "base");

        assert_eq!(resolved.name, "base");
        assert_eq!(resolved.constants.map.get("DB_USER").unwrap(), "denis");
        assert_eq!(resolved.services.len(), 1);
    }

    // ---- `file:` secrets ----

    /// Helper: write `content` to a fresh temp file and return its path.
    fn temp_secret_file(tag: &str, content: &str) -> std::path::PathBuf {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time must be after unix epoch")
            .as_nanos();
        let path = env::temp_dir().join(format!("doka-f0012-{tag}-{suffix}.secret"));
        std::fs::write(&path, content).expect("secret test file must be writable");
        path
    }

    /// Helper: point env var `name` at `path` with the `file:` prefix.
    fn set_file_env(name: &str, path: &Path) {
        unsafe { env::set_var(name, format!("file:{}", path.display())) };
    }

    #[test]
    fn file_secret_resolves_to_its_content_without_trailing_newline() {
        let path = temp_secret_file("lf", "s3cret\n");
        set_file_env("F0012_TEST_LF", &path);
        let resolved = resolve_env_values("pwd=[[F0012_TEST_LF]]").expect("file secret must resolve");
        assert_eq!(resolved.get("F0012_TEST_LF").unwrap(), "s3cret");
    }

    #[test]
    fn file_secret_strips_crlf() {
        let path = temp_secret_file("crlf", "s3cret\r\n");
        set_file_env("F0012_TEST_CRLF", &path);
        let resolved = resolve_env_values("[[F0012_TEST_CRLF]]").expect("file secret must resolve");
        assert_eq!(resolved.get("F0012_TEST_CRLF").unwrap(), "s3cret");
    }

    #[test]
    fn file_secret_keeps_inner_and_trailing_spaces() {
        let path = temp_secret_file("spaces", "a b \n");
        set_file_env("F0012_TEST_SPACES", &path);
        let resolved = resolve_env_values("[[F0012_TEST_SPACES]]").expect("file secret must resolve");
        assert_eq!(resolved.get("F0012_TEST_SPACES").unwrap(), "a b ");
    }

    #[test]
    fn value_without_prefix_is_unchanged() {
        unsafe { env::set_var("F0012_TEST_PLAIN", "me@x.net") };
        let resolved = resolve_env_values("[[F0012_TEST_PLAIN]]").expect("plain value must resolve");
        assert_eq!(resolved.get("F0012_TEST_PLAIN").unwrap(), "me@x.net");
    }

    #[test]
    fn file_secret_is_read_once() {
        let path = temp_secret_file("once", "KEY\n");
        set_file_env("F0012_TEST_ONCE", &path);
        let first = resolve_env_values("[[F0012_TEST_ONCE]] and [[F0012_TEST_ONCE]]").expect("must resolve");
        assert_eq!(first.get("F0012_TEST_ONCE").unwrap(), "KEY");

        // The file is gone: a second resolution can only come from the cache.
        std::fs::remove_file(&path).expect("secret test file must be removable");
        let second = resolve_env_values("[[F0012_TEST_ONCE]]").expect("cached value must resolve");
        assert_eq!(second.get("F0012_TEST_ONCE").unwrap(), "KEY");
    }

    #[test]
    fn read_secret_file_strips_line_breaks() {
        let lf = temp_secret_file("key-lf", "KEY\n");
        let crlf = temp_secret_file("key-crlf", "KEY\r\n");
        assert_eq!(read_secret_file(&lf).unwrap(), "KEY");
        assert_eq!(read_secret_file(&crlf).unwrap(), "KEY");
    }

    #[test]
    fn read_secret_file_rejects_an_unreadable_path() {
        let missing = env::temp_dir().join("doka-f0012-this-file-does-not-exist.secret");
        assert!(read_secret_file(&missing).is_err());
    }

    #[test]
    fn read_secret_file_rejects_an_empty_file() {
        let empty = temp_secret_file("empty", "\n");
        assert!(read_secret_file(&empty).is_err());
    }

    #[test]
    fn read_config_sets_the_cek_property_from_a_file_secret() {
        let cek_path = temp_secret_file("cek", "KEY\n");
        set_file_env("F0012_TEST_CEK", &cek_path);

        let config = r#"{
            "clusters": [
                {
                    "name": "f0012_test",
                    "constants": {},
                    "properties": { "cek": "[[F0012_TEST_CEK]]" },
                    "services": [
                        { "name": "f0012-service", "properties": { "server.port": "1" } }
                    ]
                }
            ]
        }"#;
        let config_path = temp_secret_file("config", config);
        unsafe { env::set_var("F0012_TEST_CLUSTER_PROFILE", "f0012_test") };

        let props = read_config(
            "f0012-service",
            &Some(config_path.display().to_string()),
            &Some("F0012_TEST_CLUSTER_PROFILE".to_string()),
        );

        assert_eq!(props.get("cek").unwrap(), "KEY");
    }
}
