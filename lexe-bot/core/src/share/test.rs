use lexe_crypto::rng::FastRng;
use serde::Deserialize;

use super::*;

const ID: &str = "0123456789abcdef0123456789abcdef";

fn key(byte: u8) -> ShareKey {
    ShareKey::new(Secret::new([byte; 32]))
}

fn document() -> Document {
    Document {
        metadata: Metadata {
            file_name: "notes.md".to_owned(),
            title: "Résumé".to_owned(),
            media_type: "text/markdown".to_owned(),
        },
        data: vec![0, 1, 2, 0xff],
    }
}

#[test]
fn reader_links_round_trip() {
    let link = ShareLink {
        id: ID.parse().unwrap(),
        key: key(255),
    };
    let url = link.to_url();
    let parsed = url.expose_secret().parse::<ShareLink>().unwrap();
    assert_eq!(parsed.id, link.id);
    assert!(parsed.key.0.expose_secret() == link.key.0.expose_secret());
    assert_eq!(format!("{link:?}"), "ShareLink([REDACTED])");
    assert!(format!("{:?}", link.key).contains("[REDACTED "));
    assert!(!format!("{url:?}").contains("#k="));
}

#[test]
fn reader_links_refuse_keys_outside_the_fragment_and_noncanonical_urls() {
    let encoded = "A".repeat(43);
    for url in [
        format!("http://share.lexe.bot/{ID}#k={encoded}"),
        format!("https://share.lexe.bot.evil.example/{ID}#k={encoded}"),
        format!("{ORIGIN}{ID}/{encoded}"),
        format!("{ORIGIN}{ID}?k={encoded}"),
        format!("{ORIGIN}{ID}?x=0#k={encoded}"),
        format!("{ORIGIN}{ID}/{encoded}#k={encoded}"),
        format!("{ORIGIN}{ID}#k={encoded}&x=1"),
        format!("{ORIGIN}{ID}#k={encoded}="),
        format!("{ORIGIN}{ID}#k={encoded}#"),
        format!("{ORIGIN}{ID}#k={}", "A".repeat(42)),
        format!("{ORIGIN}{ID}#k={}B", "A".repeat(42)),
        format!("{ORIGIN}{ID}#k={}+", "A".repeat(42)),
        format!("{ORIGIN}{ID}#k={}!", "A".repeat(42)),
        format!("{ORIGIN}{}#k={encoded}", ID.to_ascii_uppercase()),
        format!("{ORIGIN}{}#k={encoded}", &ID[1..]),
        format!("{ORIGIN}%30{}#k={encoded}", &ID[1..]),
    ] {
        assert!(url.parse::<ShareLink>().is_err());
    }
}

#[test]
fn seal_round_trips_and_samples_again_for_the_same_key() {
    let mut rng = FastRng::from_u64(42);
    let key = key(1);
    let doc = document();
    let first = seal(&mut rng, &key, &doc).unwrap();
    let second = seal(&mut rng, &key, &doc).unwrap();
    assert_ne!(first, second);
    assert!(open(&key, &first).unwrap() == doc);
    assert!(open(&key, &second).unwrap() == doc);
}

#[test]
fn open_refuses_a_wrong_key_and_every_tampered_or_truncated_region() {
    let mut rng = FastRng::from_u64(42);
    let sealed = seal(&mut rng, &key(1), &document()).unwrap();
    assert!(matches!(open(&key(2), &sealed), Err(OpenError::Decrypt)));
    let mut tampered = sealed.clone();
    for (index, byte) in sealed.iter().copied().enumerate() {
        tampered[index] ^= 1;
        assert!(open(&key(1), &tampered).is_err(), "byte {index}");
        assert!(open(&key(1), &sealed[..index]).is_err(), "prefix {index}");
        tampered[index] = byte;
    }
    tampered[0] = VERSION + 1;
    assert!(matches!(open(&key(1), &tampered), Err(OpenError::Version)));
}

#[test]
fn open_refuses_an_authenticated_bad_field() {
    let mut rng = FastRng::from_u64(42);
    let key = key(1);
    for field in [&[0xff; 4][..], &[0, 0, 0, 1, 0xff]] {
        let mut sealed = key.aes().encrypt(&mut rng, AAD, None, &|out| {
            out.extend_from_slice(field);
        });
        sealed.insert(0, VERSION);
        assert!(matches!(open(&key, &sealed), Err(OpenError::Document)));
    }
}

#[test]
fn seal_and_open_bound_the_complete_envelope() {
    let mut rng = FastRng::from_u64(42);
    let key = key(1);
    let mut doc = document();
    doc.data.resize(doc.metadata.max_data_len().unwrap(), 0);
    let mut sealed = seal(&mut rng, &key, &doc).unwrap();
    assert_eq!(sealed.len(), MAX_SEALED_LEN);
    assert!(open(&key, &sealed).unwrap() == doc);
    sealed.push(0);
    assert!(matches!(open(&key, &sealed), Err(OpenError::TooLong)));
    doc.data.push(0);
    let err = seal(&mut rng, &key, &doc).unwrap_err();
    assert_eq!(
        err,
        TooLong {
            len: MAX_SEALED_LEN + 1,
            max: MAX_SEALED_LEN
        }
    );
}

#[derive(Deserialize)]
struct Vector {
    key: String,
    document: VectorDocument,
    sealed: String,
}

#[derive(Deserialize)]
struct VectorDocument {
    file_name: String,
    title: String,
    media_type: String,
    data: String,
}

#[test]
fn opens_webcrypto_vectors() {
    let vectors: Vec<Vector> =
        serde_json::from_str(include_str!("../../tests/share-vectors.json"))
            .unwrap();
    assert_eq!(vectors.len(), 3);
    for vector in vectors {
        let link = format!("{ORIGIN}{ID}#k={}", vector.key);
        let link = link.parse::<ShareLink>().unwrap();
        let sealed = URL_SAFE_NO_PAD.decode(vector.sealed).unwrap();
        let doc = open(&link.key, &sealed).unwrap();
        assert!(doc.metadata.file_name == vector.document.file_name);
        assert!(doc.metadata.title == vector.document.title);
        assert!(doc.metadata.media_type == vector.document.media_type);
        assert!(
            doc.data == URL_SAFE_NO_PAD.decode(vector.document.data).unwrap()
        );
    }
}
