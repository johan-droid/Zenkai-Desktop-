use anyhow::{Context, Result};

const SERVICE_NAME: &str = "zenkai-desktop";

pub fn store_secret(account: &str, secret: &str) -> Result<()> {
    let entry = keyring::Entry::new(SERVICE_NAME, account).context("keyring entry init")?;
    entry
        .set_password(secret)
        .context("OS keyring set_password failed")?;
    Ok(())
}

pub fn load_secret(account: &str) -> Result<Option<String>> {
    let entry = keyring::Entry::new(SERVICE_NAME, account).context("keyring entry init")?;
    match entry.get_password() {
        Ok(val) => Ok(Some(val)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(anyhow::anyhow!("OS keyring get_password failed: {e}")),
    }
}

pub fn delete_secret(account: &str) -> Result<()> {
    let entry = keyring::Entry::new(SERVICE_NAME, account).context("keyring entry init")?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(anyhow::anyhow!("OS keyring delete_credential failed: {e}")),
    }
}
