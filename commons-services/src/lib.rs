use std::process::exit;

use log::error;

use common_config::properties::get_prop_value;
use common_config::property_name::COMMON_EDIBLE_KEY_PROPERTY;
use commons_error::*;

pub mod database_lib;
pub mod key_lib;
pub mod session_lib;
pub mod token_lib;
pub mod x_request_id;

#[macro_export]
macro_rules! try_or_return {
    ($result:expr, $fn_error_value:expr) => {{
        match $result {
            Ok(es) => es,
            Err(e) => {
                return $fn_error_value(e); // evaluate the closure and return
            }
        }
    }};
}

/// Stop the server when the configuration gives no Common Edible Key
pub fn check_cek() {
    if get_prop_value(COMMON_EDIBLE_KEY_PROPERTY).unwrap_or_default().is_empty() {
        log_error!("💣 The configuration has no [{}] property", COMMON_EDIBLE_KEY_PROPERTY);
        exit(-28);
    }
}
