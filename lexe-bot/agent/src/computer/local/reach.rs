//! What a machine home's agent reaches in the folders the user governs: the
//! user's home folder and those other drives mount in. The user shares some
//! of them, places that hold keys or logins are guarded, and what programs
//! need to run is the agent's.

use std::path::{Path, PathBuf};

/// What the agent may do at a path, each more than the one before.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum Reach {
    /// Neither read, list nor change it.
    None,
    /// Read and list it.
    Read,
    /// Also add to, change, rename and remove it.
    Change,
}

/// The places that decide the agent's reach in the governed roots.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Whitelist {
    /// The governed roots, by their real paths. Outside them the agent
    /// reaches all but the protected places, and inside them only what a
    /// place gives it.
    pub roots: Vec<PathBuf>,
    pub places: Vec<Place>,
}

/// A place that gives the agent its reach in all it holds, but what a
/// deeper place holds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    /// Its real path; a link's own path, as replacing the link writes
    /// there; or its path through a link above it, as replacing that link
    /// with a folder puts the place there.
    pub path: PathBuf,
    pub kind: PlaceKind,
}

/// Why a place gives the reach it does. Of two places equally deep, the
/// later kind decides.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum PlaceKind {
    /// What programs need to run, which they read, or a cache, which they
    /// change.
    Tool(Reach),
    /// A place that holds keys or logins, closed unless shared by name.
    Guarded,
    /// A folder the user shares, to read or change.
    Shared(Reach),
}

impl Whitelist {
    /// The agent's reach at the real path `real`. Inside the roots, it is
    /// what the place that decides gives, none if no place holds it.
    /// Outside them, it is all of it, but in a guarded place that a link
    /// in a root leads to.
    pub fn reach(&self, real: &Path) -> Reach {
        let kind = self.decider(real).map(|place| place.kind);
        match (self.governs(real), kind) {
            (true, kind) => kind.map_or(Reach::None, PlaceKind::reach),
            (false, Some(PlaceKind::Guarded)) => Reach::None,
            (false, _) => Reach::Change,
        }
    }

    /// Whether a root holds `real`.
    pub fn governs(&self, real: &Path) -> bool {
        self.roots.iter().any(|root| real.starts_with(root))
    }

    /// The place that decides `real`'s reach: the deepest of those that
    /// hold it, the later kind of those equally deep.
    fn decider(&self, real: &Path) -> Option<&Place> {
        self.places
            .iter()
            .filter(|place| real.starts_with(&place.path))
            .max_by_key(|place| (place.path.components().count(), place.kind))
    }
}

impl PlaceKind {
    /// What the place gives the agent.
    pub fn reach(self) -> Reach {
        match self {
            Self::Tool(reach) | Self::Shared(reach) => reach,
            Self::Guarded => Reach::None,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn place(path: &str, kind: PlaceKind) -> Place {
        Place {
            path: PathBuf::from(path),
            kind,
        }
    }

    fn whitelist(places: Vec<Place>) -> Whitelist {
        Whitelist {
            roots: vec![PathBuf::from("/home/u"), PathBuf::from("/mnt")],
            places,
        }
    }

    /// Outside the roots all is open but a guarded place; inside, what no
    /// place holds is closed.
    #[test]
    fn only_the_roots_are_governed() {
        let whitelist = whitelist(vec![
            place("/opt/keys", PlaceKind::Guarded),
            place("/opt/cache", PlaceKind::Tool(Reach::Read)),
        ]);
        assert_eq!(whitelist.reach(Path::new("/etc/hosts")), Reach::Change);
        assert_eq!(whitelist.reach(Path::new("/opt/keys/id")), Reach::None);
        assert_eq!(whitelist.reach(Path::new("/opt/cache/a")), Reach::Change);
        // By component, not by text.
        assert_eq!(whitelist.reach(Path::new("/home/user")), Reach::Change);
        assert_eq!(whitelist.reach(Path::new("/home/u")), Reach::None);
        assert_eq!(whitelist.reach(Path::new("/home/u/a")), Reach::None);
        assert_eq!(whitelist.reach(Path::new("/mnt/disk/a")), Reach::None);
    }

    /// The deepest place decides: a guarded place in a share stays closed,
    /// and a share of it opens it.
    #[test]
    fn the_deepest_place_decides() {
        let mut places = vec![
            place("/home/u", PlaceKind::Shared(Reach::Change)),
            place("/home/u/.ssh", PlaceKind::Guarded),
            place("/home/u/docs", PlaceKind::Shared(Reach::Read)),
            place("/home/u/docs/site", PlaceKind::Shared(Reach::Change)),
        ];
        let reach = |places: &[Place], path: &str| {
            whitelist(places.to_vec()).reach(Path::new(path))
        };
        assert_eq!(reach(&places, "/home/u/a"), Reach::Change);
        assert_eq!(reach(&places, "/home/u/.ssh/id"), Reach::None);
        assert_eq!(reach(&places, "/home/u/docs/a"), Reach::Read);
        assert_eq!(reach(&places, "/home/u/docs/site/a"), Reach::Change);

        places.push(place("/home/u/.ssh", PlaceKind::Shared(Reach::Read)));
        assert_eq!(reach(&places, "/home/u/.ssh/id"), Reach::Read);
    }

    /// At equal depth a share outranks a guarded place, which outranks a
    /// tool place.
    #[test]
    fn a_share_outranks_a_guarded_place_outranks_a_tool_place() {
        let tool = place("/home/u/.cache", PlaceKind::Tool(Reach::Change));
        let guarded = place("/home/u/.cache", PlaceKind::Guarded);
        let shared = place("/home/u/.cache", PlaceKind::Shared(Reach::Read));
        let path = Path::new("/home/u/.cache/a");
        let reach = |places: &[&Place]| {
            let places = places.iter().copied().cloned().collect();
            whitelist(places).reach(path)
        };
        assert_eq!(reach(&[&tool]), Reach::Change);
        assert_eq!(reach(&[&tool, &guarded]), Reach::None);
        assert_eq!(reach(&[&shared, &guarded, &tool]), Reach::Read);
    }
}
