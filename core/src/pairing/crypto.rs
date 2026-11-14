//! Pairing derivations (unchanged from spikes S1/S2, so they interoperate).
//!
//! - Confirmation code: `SHA256("axihub/0 pair-code" ‖ exporter ‖ pk_initiator ‖ pk_responder ‖
//!   Ni ‖ Nr)`, first 8 bytes big-endian mod 10⁶, shown as `"123 456"`. The nonces go through
//!   commit-and-reveal (`pair.commit` carries `SHA256(Nr)`), so neither side can steer the code.
//! - Token proof: `HMAC-SHA256(secret, "axihub/0 pair-token" ‖ exporter ‖ pk_initiator ‖
//!   pk_responder)`, bound to the connection so it cannot be replayed.
//! - Token: `axihub0:<id hex>:<16-byte secret b64url>:<expiry unix seconds>:<name b64url>`.

use anyhow::{Result, anyhow, bail};
use hmac::{Hmac, KeyInit, Mac};
use iroh::{PublicKey, endpoint::Connection};
use sha2::{Digest, Sha256};

pub const HEX: data_encoding::Encoding = data_encoding::HEXLOWER;
const B64: data_encoding::Encoding = data_encoding::BASE64URL_NOPAD;

/// TLS exporter secret for this connection (RFC 5705 / RFC 8446 section 7.5).
pub fn exporter(conn: &Connection) -> Result<[u8; 32]> {
    let mut out = [0u8; 32];
    conn.export_keying_material(&mut out, b"EXPORTER-axihub/0 pairing", b"")
        .map_err(|e| anyhow!("export_keying_material failed: {e:?}"))?;
    Ok(out)
}

pub fn commitment(nonce: &[u8]) -> Vec<u8> {
    Sha256::digest(nonce).to_vec()
}

pub fn six_digit_code(exp: &[u8; 32], ini: &PublicKey, resp: &PublicKey, n_i: &[u8], n_r: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"axihub/0 pair-code");
    h.update(exp);
    h.update(ini.as_bytes());
    h.update(resp.as_bytes());
    h.update(n_i);
    h.update(n_r);
    let d = h.finalize();
    let n = u64::from_be_bytes(d[..8].try_into().expect("8 bytes")) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

fn token_mac(secret: &[u8], exp: &[u8; 32], ini: &PublicKey, resp: &PublicKey) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret).expect("HMAC takes any key length");
    mac.update(b"axihub/0 pair-token");
    mac.update(exp);
    mac.update(ini.as_bytes());
    mac.update(resp.as_bytes());
    mac
}

pub fn token_proof(secret: &[u8], exp: &[u8; 32], ini: &PublicKey, resp: &PublicKey) -> Vec<u8> {
    token_mac(secret, exp, ini, resp).finalize().into_bytes().to_vec()
}

/// Constant-time check of a token proof.
pub fn verify_token_proof(secret: &[u8], exp: &[u8; 32], ini: &PublicKey, resp: &PublicKey, proof: &[u8]) -> bool {
    token_mac(secret, exp, ini, resp).verify_slice(proof).is_ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub id: PublicKey,
    pub secret: Vec<u8>,
    /// Unix seconds.
    pub expires: u64,
    pub name: String,
}

impl Token {
    pub fn format(&self) -> String {
        format!("axihub0:{}:{}:{}:{}", self.id, B64.encode(&self.secret), self.expires, B64.encode(self.name.as_bytes()))
    }

    pub fn is_expired(&self, now_secs: u64) -> bool {
        now_secs > self.expires
    }
}

/// Parses a token. All whitespace is removed first (a pasted token may be wrapped across lines);
/// no part of a valid token contains any.
pub fn parse_token(s: &str) -> Result<Token> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let parts: Vec<&str> = s.split(':').collect();
    let [prefix, id, secret, expires, name] = parts[..] else { bail!("not a pairing token: expected 5 ':'-separated parts") };
    if prefix != "axihub0" {
        bail!("not an axihub0 pairing token");
    }
    let secret = B64.decode(secret.as_bytes()).map_err(|e| anyhow!("bad token secret: {e}"))?;
    if secret.len() < 16 {
        bail!("token secret too short");
    }
    Ok(Token {
        id: id.parse().map_err(|e| anyhow!("bad device id in token: {e}"))?,
        secret,
        expires: expires.parse().map_err(|e| anyhow!("bad expiry in token: {e}"))?,
        name: String::from_utf8(B64.decode(name.as_bytes()).map_err(|e| anyhow!("bad name in token: {e}"))?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_roundtrip_and_expiry() {
        let key = iroh::SecretKey::generate().public();
        let t = Token { id: key, secret: vec![7u8; 16], expires: 1_900_000_000, name: "حاسوب عمر".into() };
        let s = t.format();
        assert!(s.starts_with("axihub0:"));
        let p = parse_token(&format!("  {s}\n")).unwrap();
        assert_eq!(p, t);
        // Wrapped when pasted from a chat or a terminal.
        let (head, tail) = s.split_at(30);
        assert_eq!(parse_token(&format!("{head}\r\n  {tail} ")).unwrap(), t);
        assert!(!p.is_expired(1_900_000_000));
        assert!(p.is_expired(1_900_000_001));
    }

    #[test]
    fn token_parsing_rejects_garbage() {
        let key = iroh::SecretKey::generate().public();
        let good = Token { id: key, secret: vec![1u8; 16], expires: 5, name: "n".into() }.format();
        assert!(parse_token("axihub0:bad").is_err());
        assert!(parse_token(&good.replace("axihub0", "other")).is_err());
        assert!(parse_token(&good.replacen(&key.to_string(), "zz", 1)).is_err());
        let short = Token { id: key, secret: vec![1u8; 4], expires: 5, name: "n".into() }.format();
        assert!(parse_token(&short).is_err());
        let parts: Vec<&str> = good.split(':').collect();
        assert!(parse_token(&format!("{}:{}:{}:soon:{}", parts[0], parts[1], parts[2], parts[4])).is_err());
    }

    /// The S1 format, built by hand as S1 does, parses (wire compatibility).
    #[test]
    fn spike_token_parses() {
        let key = iroh::SecretKey::generate().public();
        let t = format!("axihub0:{key}:{}:{}:{}", B64.encode(&[9u8; 16]), 1_800_000_000u64, B64.encode(b"Study PC"));
        assert_eq!(parse_token(&t).unwrap().name, "Study PC");
    }

    #[test]
    fn code_is_six_digits_and_depends_on_every_input() {
        let a = iroh::SecretKey::generate().public();
        let b = iroh::SecretKey::generate().public();
        let exp = [1u8; 32];
        let c = six_digit_code(&exp, &a, &b, &[1; 16], &[2; 16]);
        assert_eq!(c.len(), 7);
        assert_eq!(c.as_bytes()[3], b' ');
        assert!(c.chars().filter(|ch| *ch != ' ').all(|ch| ch.is_ascii_digit()));
        assert_eq!(c, six_digit_code(&exp, &a, &b, &[1; 16], &[2; 16]));
        assert_ne!(c, six_digit_code(&exp, &a, &b, &[1; 16], &[3; 16]));
        assert_ne!(c, six_digit_code(&exp, &a, &b, &[4; 16], &[2; 16]));
        assert_ne!(c, six_digit_code(&exp, &b, &a, &[1; 16], &[2; 16]));
        assert_ne!(c, six_digit_code(&[2u8; 32], &a, &b, &[1; 16], &[2; 16]));
    }

    /// Known-answer tests, computed independently (Python hashlib/hmac) from the formulas in
    /// docs/04-protocol.md. They pin the derivations so a refactor cannot silently break
    /// compatibility with devices running the spike code.
    #[test]
    fn known_answers() {
        let a = iroh::SecretKey::from_bytes(&[1u8; 32]).public();
        let b = iroh::SecretKey::from_bytes(&[2u8; 32]).public();
        assert_eq!(a.to_string(), "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c");
        assert_eq!(b.to_string(), "8139770ea87d175f56a35466c34c7ecccb8d8a91b4ee37a25df60f5b8fc9b394");
        assert_eq!(six_digit_code(&[3u8; 32], &a, &b, &[4; 16], &[5; 16]), "625 004");
        assert_eq!(
            HEX.encode(&token_proof(&[6u8; 16], &[3u8; 32], &a, &b)),
            "50a92844447675928a6fb75d199c42b6d5dc449c39fee8ea85cf34ef25562e80"
        );
    }

    #[test]
    fn proof_verifies_only_for_the_same_inputs() {
        let a = iroh::SecretKey::generate().public();
        let b = iroh::SecretKey::generate().public();
        let exp = [9u8; 32];
        let p = token_proof(&[1u8; 16], &exp, &a, &b);
        assert!(verify_token_proof(&[1u8; 16], &exp, &a, &b, &p));
        assert!(!verify_token_proof(&[2u8; 16], &exp, &a, &b, &p));
        assert!(!verify_token_proof(&[1u8; 16], &[8u8; 32], &a, &b, &p));
        assert!(!verify_token_proof(&[1u8; 16], &exp, &b, &a, &p));
        assert_eq!(commitment(&[1u8; 16]).len(), 32);
    }
}
