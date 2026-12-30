use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use std::{env, error::Error, fs};

fn decode(input: &str) -> Result<String, Box<dyn Error>> {
    Ok(String::from_utf8(STANDARD.decode(input.trim())?)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [path, public_key, version, original_name] = args.as_slice() else {
        return Err("expected an artifact, public key, version and original filename".into());
    };
    let key = PublicKey::decode(&decode(public_key)?)?;
    let signature = Signature::decode(&decode(&fs::read_to_string(format!("{path}.sig"))?)?)?;
    key.verify(&fs::read(path)?, &signature, true)?;

    // The global signature covers the trusted comment. Inspect it only after verification.
    let fields = signature.trusted_comment().split('\t').collect::<Vec<_>>();
    let field = |prefix: &str| {
        let mut values = fields.iter().filter_map(|v| v.strip_prefix(prefix));
        values.next().filter(|_| values.next().is_none())
    };
    if field("version:") != Some(version.as_str()) || field("file:") != Some(original_name.as_str())
    {
        return Err("signed filename or version mismatch".into());
    }
    Ok(())
}
