//! The log's Merkle tree as RFC 6962 defines it, over leaf hashes: roots, and
//! the inclusion and consistency proofs the log hands out. Clients verify
//! inclusion with `lexe_cloud_attest::log`; only witnesses check consistency.

use lexe_cloud_core::{
    log::{empty_root, node_hash},
    measure::Sha256Digest,
};

/// MTH: the root of the tree over `leaves`.
pub fn root(leaves: &[Sha256Digest]) -> Sha256Digest {
    match leaves {
        [] => empty_root(),
        [leaf] => *leaf,
        _ => {
            let (left, right) = leaves.split_at(split(leaves.len()));
            node_hash(&root(left), &root(right))
        }
    }
}

/// PATH: the audit path of the leaf at `index`, from the leaf up (RFC 6962,
/// section 2.1.1).
pub fn inclusion_proof(
    leaves: &[Sha256Digest],
    index: usize,
) -> Vec<Sha256Digest> {
    assert!(index < leaves.len(), "Leaf {index} is not in the tree");
    let mut path = Vec::new();
    inclusion_path(leaves, index, &mut path);
    path
}

fn inclusion_path(
    leaves: &[Sha256Digest],
    index: usize,
    path: &mut Vec<Sha256Digest>,
) {
    if leaves.len() <= 1 {
        return;
    }
    let (left, right) = leaves.split_at(split(leaves.len()));
    if index < left.len() {
        inclusion_path(left, index, path);
        path.push(root(right));
    } else {
        inclusion_path(right, index - left.len(), path);
        path.push(root(left));
    }
}

/// PROOF: that the tree of the first `old_size` leaves is a prefix of the
/// tree over all `leaves` (RFC 6962, section 2.1.2). Empty if `old_size` is
/// 0, as the witness protocol wants, or all of them.
pub fn consistency_proof(
    leaves: &[Sha256Digest],
    old_size: usize,
) -> Vec<Sha256Digest> {
    assert!(old_size <= leaves.len(), "Tree is smaller than {old_size}");
    let mut proof = Vec::new();
    if old_size > 0 {
        subproof(old_size, leaves, true, &mut proof);
    }
    proof
}

/// SUBPROOF, where `complete` says whether the old tree's root is a node of
/// the subtree over `leaves`, so the verifier has it already.
fn subproof(
    old_size: usize,
    leaves: &[Sha256Digest],
    complete: bool,
    proof: &mut Vec<Sha256Digest>,
) {
    if old_size == leaves.len() {
        if !complete {
            proof.push(root(leaves));
        }
        return;
    }
    let (left, right) = leaves.split_at(split(leaves.len()));
    if old_size <= left.len() {
        subproof(old_size, left, complete, proof);
        proof.push(root(right));
    } else {
        subproof(old_size - left.len(), right, false, proof);
        proof.push(root(left));
    }
}

/// Whether `proof` shows the tree (`old_size`, `old_root`) is a prefix of
/// (`new_size`, `new_root`) (RFC 9162, section 2.1.4.2, with its names). The
/// empty tree is a prefix of every tree, with an empty proof.
pub fn verify_consistency(
    old_size: u64,
    old_root: &Sha256Digest,
    new_size: u64,
    new_root: &Sha256Digest,
    proof: &[Sha256Digest],
) -> bool {
    if old_size == 0 || old_size == new_size {
        return proof.is_empty() && (old_size == 0 || old_root == new_root);
    }
    if old_size > new_size || proof.is_empty() {
        return false;
    }

    // A power-of-two old tree is a node of the new one, so the proof omits
    // its root.
    let (first, rest) = if old_size.is_power_of_two() {
        (old_root, proof)
    } else {
        proof.split_first().expect("Not empty")
    };
    let (mut fn_, mut sn) = (old_size - 1, new_size - 1);
    while fn_ & 1 == 1 {
        fn_ >>= 1;
        sn >>= 1;
    }
    let (mut fr, mut sr) = (*first, *first);
    for c in rest {
        if sn == 0 {
            return false;
        }
        if fn_ & 1 == 1 || fn_ == sn {
            fr = node_hash(c, &fr);
            sr = node_hash(c, &sr);
            while fn_ & 1 == 0 && fn_ != 0 {
                fn_ >>= 1;
                sn >>= 1;
            }
        } else {
            sr = node_hash(&sr, c);
        }
        fn_ >>= 1;
        sn >>= 1;
    }
    sn == 0 && fr == *old_root && sr == *new_root
}

/// The largest power of two smaller than `n`, for `n >= 2`: the size of the
/// left subtree.
fn split(n: usize) -> usize {
    1 << (n - 1).ilog2()
}

#[cfg(test)]
mod test {
    use lexe_cloud_attest::log::verify_inclusion;
    use lexe_cloud_core::log::{Checkpoint, InclusionProof, leaf_hash};

    use super::*;

    /// The first eight leaves of the RFC 6962 test vectors.
    const LEAVES: [&[u8]; 8] = [
        b"",
        b"\x00",
        b"\x10",
        b"\x20\x21",
        b"\x30\x31",
        b"\x40\x41\x42\x43",
        b"\x50\x51\x52\x53\x54\x55\x56\x57",
        b"\x60\x61\x62\x63\x64\x65\x66\x67\x68\x69\x6a\x6b\x6c\x6d\x6e\x6f",
    ];

    fn rfc_leaves() -> Vec<Sha256Digest> {
        LEAVES.iter().map(|leaf| leaf_hash(leaf)).collect()
    }

    /// Distinct leaf hashes for trees of any size.
    fn leaves(n: usize) -> Vec<Sha256Digest> {
        (0..n).map(|i| leaf_hash(&i.to_be_bytes())).collect()
    }

    fn hexes(digests: &[Sha256Digest]) -> Vec<String> {
        digests.iter().map(|d| d.to_string()).collect()
    }

    /// The RFC 6962 test vectors' roots, recomputed with Python's `hashlib`.
    #[test]
    fn rfc6962_roots() {
        let roots = [
            "6e340b9cffb37a989ca544e6bb780a2c78901d3fb33738768511a30617afa01d",
            "fac54203e7cc696cf0dfcb42c92a1d9dbaf70ad9e621f4bd8d98662f00e3c125",
            "aeb6bcfe274b70a14fb067a5e5578264db0fa9b51af5e0ba159158f329e06e77",
            "d37ee418976dd95753c1c73862b9398fa2a2cf9b4ff0fdfe8b30cd95209614b7",
            "4e3bbb1f7b478dcfe71fb631631519a3bca12c9aefca1612bfce4c13a86264d4",
            "76e67dadbcdf1e10e1b74ddc608abd2f98dfb16fbce75277b5232a127f2087ef",
            "ddb89be403809e325750d3d263cd78929c2942b7942a34b77e122c9594a74c8c",
            "5dc9da79a70659a9ad559cb701ded9a2ab9d823aad2f4960cfe370eff4604328",
        ];
        let leaves = rfc_leaves();
        for (n, expected) in roots.iter().enumerate() {
            assert_eq!(root(&leaves[..=n]).to_string(), *expected);
        }
        assert_eq!(root(&[]), empty_root());
    }

    /// The RFC 6962 test vectors' consistency proofs, recomputed likewise.
    #[test]
    fn rfc6962_consistency_proofs() {
        let leaves = rfc_leaves();
        assert_eq!(
            hexes(&consistency_proof(&leaves, 4)),
            [
                "6b47aaf29ee3c2af9af889bc1fb9254dabd31177f16232dd6aab035ca39bf6e4"
            ]
        );
        assert_eq!(
            hexes(&consistency_proof(&leaves, 6)),
            [
                "0ebc5d3437fbe2db158b9f126a1d118e308181031d0a949f8dededebc558ef6a",
                "ca854ea128ed050b41b35ffc1b87b8eb2bde461e9e3b5596ece6b9d5975a0ae0",
                "d37ee418976dd95753c1c73862b9398fa2a2cf9b4ff0fdfe8b30cd95209614b7",
            ]
        );
        assert_eq!(
            hexes(&consistency_proof(&leaves, 3)),
            [
                "0298d122906dcfc10892cb53a73992fc5b9f493ea4c9badb27b791b4127a7fe7",
                "07506a85fd9dd2f120eb694f86011e5bb4662e5c415a62917033d4a9624487e7",
                "fac54203e7cc696cf0dfcb42c92a1d9dbaf70ad9e621f4bd8d98662f00e3c125",
                "6b47aaf29ee3c2af9af889bc1fb9254dabd31177f16232dd6aab035ca39bf6e4",
            ]
        );
    }

    /// Every audit path in trees of up to 33 leaves verifies with the
    /// client's verifier, and only for its own leaf.
    #[test]
    fn inclusion_proofs_verify() {
        let leaves = leaves(33);
        for n in 1..=leaves.len() {
            let tree = &leaves[..n];
            let checkpoint = Checkpoint {
                origin: "example.com/log".to_owned(),
                tree_size: n as u64,
                root_hash: root(tree),
            };
            for index in 0..n {
                let proof = InclusionProof {
                    leaf_index: index as u64,
                    hashes: inclusion_proof(tree, index),
                };
                let leaf = index.to_be_bytes();
                assert_eq!(
                    verify_inclusion(&leaf, &proof, &checkpoint),
                    Ok(())
                );
                let other = (index + 1).to_be_bytes();
                assert!(verify_inclusion(&other, &proof, &checkpoint).is_err());
            }
        }
    }

    /// Every consistency proof between trees of up to 33 leaves verifies,
    /// and not for another old root or size.
    #[test]
    fn consistency_proofs_verify() {
        let leaves = leaves(33);
        for new_size in 1..=leaves.len() {
            let new_root = root(&leaves[..new_size]);
            for old_size in 0..=new_size {
                let old_root = root(&leaves[..old_size]);
                let proof = consistency_proof(&leaves[..new_size], old_size);
                let (old, new) = (old_size as u64, new_size as u64);
                assert!(
                    verify_consistency(old, &old_root, new, &new_root, &proof),
                    "{old_size} -> {new_size}"
                );
                if old_size == 0 {
                    continue;
                }
                let other_root = leaf_hash(b"fork");
                assert!(!verify_consistency(
                    old,
                    &other_root,
                    new,
                    &new_root,
                    &proof
                ));
                assert!(!verify_consistency(
                    old,
                    &old_root,
                    new,
                    &other_root,
                    &proof
                ));
                if old_size < new_size {
                    let other_size = old + 1;
                    assert!(!verify_consistency(
                        other_size, &old_root, new, &new_root, &proof
                    ));
                }
            }
        }
    }
}
