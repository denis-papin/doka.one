use colored::Colorize;

use crate::value_list::ListError;

/// Show a text with its faulty character in red, a caret under it, and the message.
/// The index counts from 0. It is clamped, so that it never goes out of the text.
pub(crate) fn print_error_at(title: &str, text: &str, index: usize, message: &str) {
    let chars: Vec<char> = text.chars().collect();
    let idx = index.min(chars.len().saturating_sub(1));

    let prefix: String = chars[..idx].iter().collect();
    let faulty: String = chars.get(idx).map(|c| c.to_string()).unwrap_or_default();
    let suffix: String = chars[idx.saturating_add(1).min(chars.len())..].iter().collect();

    eprintln!();
    eprintln!("  {}:", title);
    eprintln!("    {}{}{}", prefix, faulty.red().bold(), suffix);
    eprintln!("    {}{}", " ".repeat(idx), "^".red().bold());
    eprintln!("  {}", message.red());
    eprintln!();
}

/// Say why a command failed. An empty error was already shown by the command.
pub(crate) fn print_command_error(error: &anyhow::Error) {
    if let Some(e) = error.downcast_ref::<ListError>() {
        print_error_at("Values", &e.text, e.index, e.message);
        return;
    }
    let message = error.to_string();
    if !message.is_empty() {
        eprintln!("{}", format!("💣 {}", message).red());
    }
}
