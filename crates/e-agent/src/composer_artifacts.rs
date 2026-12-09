use std::io::Write;

pub(crate) async fn save_temp_paste(text: String) -> Result<String, String> {
    const MAX_TEMP_PASTE_BYTES: usize = 8 * 1024 * 1024;
    if text.len() > MAX_TEMP_PASTE_BYTES {
        return Err("Paste exceeds 8 MiB".into());
    }
    tokio::task::spawn_blocking(move || {
        let dir = std::path::absolute(std::env::temp_dir()).map_err(|error| error.to_string())?;
        let mut file = tempfile::Builder::new()
            .prefix("e-paste-")
            .suffix(".txt")
            .tempfile_in(dir)
            .map_err(|error| error.to_string())?;
        let path = file
            .path()
            .to_str()
            .filter(|path| !path.chars().any(char::is_control))
            .ok_or_else(|| "Temporary file path cannot be represented as text".to_owned())?;
        // A leading slash in an unquoted Unix path would route to a command.
        #[cfg(unix)]
        let path = path.replace('\\', "\\\\");
        let path = format!("\"{}\"", path.replace('"', "\\\""));
        file.write_all(text.as_bytes())
            .map_err(|error| error.to_string())?;
        file.keep().map_err(|error| error.error.to_string())?;
        Ok(path)
    })
    .await
    .map_err(|error| error.to_string())?
}
