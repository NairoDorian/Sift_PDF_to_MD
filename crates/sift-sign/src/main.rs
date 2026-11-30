//! Minisign Ed25519 release signing helper for Sift (build/CI tool only; never shipped inside
//! `sift` or `sift-app`).
//!
//! Subcommands:
//!   sift-sign keygen <secret-out> <public-out>
//!   sift-sign sign <file> <lane> <version> <commit> [--out <sig>] [--key-file <key>]
//!   sift-sign verify <file> <sig> <pub>

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        bail!("usage: sift-sign <keygen|sign|verify> ...");
    };
    match cmd {
        "keygen" => {
            if args.len() != 3 {
                bail!("usage: sift-sign keygen <secret-out> <public-out>");
            }
            keygen(Path::new(&args[1]), Path::new(&args[2]))
        }
        "sign" => {
            if args.len() < 5 {
                bail!("usage: sift-sign sign <file> <lane> <version> <commit> [--out <sig>] [--key-file <key>]");
            }
            let file = Path::new(&args[1]);
            let lane = &args[2];
            let version = &args[3];
            let commit = &args[4];
            let mut out: Option<PathBuf> = None;
            let mut key_file: Option<PathBuf> = None;
            let mut i = 5;
            while i < args.len() {
                match args[i].as_str() {
                    "--out" => {
                        i += 1;
                        out = Some(PathBuf::from(args.get(i).ok_or_else(|| anyhow!("missing value for --out"))?));
                    }
                    "--key-file" => {
                        i += 1;
                        key_file =
                            Some(PathBuf::from(args.get(i).ok_or_else(|| anyhow!("missing value for --key-file"))?));
                    }
                    other => bail!("unknown flag: {other}"),
                }
                i += 1;
            }
            let sig_path = out.unwrap_or_else(|| PathBuf::from(format!("{}.minisig", file.display())));
            sign_file(file, lane, version, commit, &sig_path, key_file.as_deref())
        }
        "verify" => {
            if args.len() != 4 {
                bail!("usage: sift-sign verify <file> <sig> <pub>");
            }
            verify_file(Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3]))
        }
        other => bail!("unknown subcommand {other:?}: expected keygen, sign, or verify"),
    }
}

fn key_id_from_pub(pub_text: &str) -> String {
    pub_text.lines().next().and_then(|l| l.rsplit(' ').next()).unwrap_or("unknown").to_string()
}

fn keygen(secret_out: &Path, public_out: &Path) -> Result<()> {
    if secret_out.exists() {
        bail!("refusing to overwrite existing secret key at {}", secret_out.display());
    }
    let pair = minisign::KeyPair::generate_unencrypted_keypair().map_err(|e| anyhow!("generating keypair: {e}"))?;
    let sk_box = pair.sk.to_box(None).map_err(|e| anyhow!("encoding secret key: {e}"))?.to_string();
    let pk_box = pair.pk.to_box().map_err(|e| anyhow!("encoding public key: {e}"))?.to_string();
    if let Some(parent) = secret_out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    if let Some(parent) = public_out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(secret_out, sk_box).with_context(|| format!("writing {}", secret_out.display()))?;
    std::fs::write(public_out, &pk_box).with_context(|| format!("writing {}", public_out.display()))?;
    let key_id = key_id_from_pub(&pk_box);
    println!("generated Sift Minisign keypair (key id: {key_id})");
    println!("  secret key: {} (keep private and back up safely; never commit!)", secret_out.display());
    println!("  public key: {}", public_out.display());
    Ok(())
}

fn sign_file(
    file: &Path,
    lane: &str,
    version: &str,
    commit: &str,
    sig_out: &Path,
    key_file: Option<&Path>,
) -> Result<()> {
    let sk_text = match key_file {
        Some(p) => std::fs::read_to_string(p).with_context(|| format!("reading key {}", p.display()))?,
        None => std::env::var("SIFT_RELEASE_KEY")
            .map_err(|_| anyhow!("SIFT_RELEASE_KEY environment variable is not set"))?,
    };
    let sk_box =
        minisign::SecretKeyBox::from_string(sk_text.trim()).map_err(|e| anyhow!("parsing secret key box: {e}"))?;
    let sk = sk_box.into_unencrypted_secret_key().map_err(|e| anyhow!("decoding unencrypted secret key: {e}"))?;

    let basename = file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("file name must be valid UTF-8: {}", file.display()))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let trusted = format!("file:{basename} version:{version} lane:{lane} commit:{commit} time:{now}");
    let untrusted = format!("Sift {version} ({lane})");

    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let sig_box = minisign::sign(None, &sk, Cursor::new(&bytes), Some(&trusted), Some(&untrusted))
        .map_err(|e| anyhow!("signing {}: {e}", file.display()))?;
    let sig_text = sig_box.into_string();

    // Immediately verify with minisign-verify against the derived public key before writing.
    let pk = minisign::PublicKey::from_secret_key(&sk).map_err(|e| anyhow!("deriving public key: {e}"))?;
    let pk_str = pk.to_box().map_err(|e| anyhow!("encoding derived public key: {e}"))?.to_string();
    let vpk = minisign_verify::PublicKey::decode(pk_str.trim()).map_err(|e| anyhow!("decoding verify key: {e}"))?;
    let vsig = minisign_verify::Signature::decode(sig_text.trim()).map_err(|e| anyhow!("decoding signature: {e}"))?;
    vpk.verify(&bytes, &vsig, false).map_err(|e| anyhow!("self-verification failed: {e}"))?;

    std::fs::write(sig_out, &sig_text).with_context(|| format!("writing {}", sig_out.display()))?;
    println!("signed {} -> {} (key {})", basename, sig_out.display(), key_id_from_pub(&pk_str));
    Ok(())
}

fn verify_file(file: &Path, sig_path: &Path, pub_path: &Path) -> Result<()> {
    let pub_text = std::fs::read_to_string(pub_path).with_context(|| format!("reading {}", pub_path.display()))?;
    let sig_text = std::fs::read_to_string(sig_path).with_context(|| format!("reading {}", sig_path.display()))?;
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let basename = file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("file name must be valid UTF-8: {}", file.display()))?;

    let pk = minisign_verify::PublicKey::decode(pub_text.trim()).map_err(|e| anyhow!("invalid public key: {e}"))?;
    let sig = minisign_verify::Signature::decode(sig_text.trim()).map_err(|e| anyhow!("invalid signature: {e}"))?;
    pk.verify(&bytes, &sig, false).map_err(|e| anyhow!("signature verification failed: {e}"))?;

    let comment = sig.trusted_comment();
    let matched_file = comment.split_whitespace().find_map(|tok| tok.strip_prefix("file:"));
    if matched_file != Some(basename) {
        bail!("signature trusted comment `{comment}` does not match file:{basename}");
    }
    println!("verified {} (key {}, trusted comment: {})", basename, key_id_from_pub(&pub_text), comment);
    Ok(())
}
